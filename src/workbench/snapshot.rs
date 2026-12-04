use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use crate::crypto::ProtectionMode;
use crate::engine;

use super::helpers::{
    amount_to_cents, cents_to_text, format_epoch_days, is_demo_source, map_engine_error,
    parse_csv_provenance, parse_iso_days, resolve_today_days, today_epoch_days,
};
use super::http::{HttpRequest, HttpResponse};
use super::state::{with_active, ActiveVault, ServerState};

pub(super) fn api_workspace(req: &HttpRequest, state: &ServerState) -> HttpResponse {
    let today_days = resolve_today_days(Some(req), None);
    let verify_objects = req
        .query
        .get("verify")
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    with_active(state, |active| {
        match build_workspace_snapshot_for_today(active, verify_objects, today_days) {
            Ok(snapshot) => HttpResponse::json(200, snapshot),
            Err(resp) => resp,
        }
    })
}

pub(super) fn build_workspace_snapshot(
    active: &ActiveVault,
    verify_objects: bool,
) -> Result<Value, HttpResponse> {
    build_workspace_snapshot_for_today(active, verify_objects, today_epoch_days())
}

pub(super) fn build_workspace_snapshot_for_today(
    active: &ActiveVault,
    verify_objects: bool,
    today_days: i64,
) -> Result<Value, HttpResponse> {
    let auth = active.auth();
    let _ = engine::sync_auto_subscriptions(&active.path, &auth);
    let raw = engine::read_workspace_data(&active.path, &auth, verify_objects)
        .map_err(|f| map_engine_error(&f.into_report()))?;

    let ann_map: BTreeMap<String, crate::store::SourceAnnotation> = raw
        .annotations
        .into_iter()
        .map(|a| (a.source_id.clone(), a))
        .collect();

    let sources = raw.sources;
    let occurrences = raw.occurrences;
    let facts = raw.facts;
    let candidates = raw.candidates;
    let extractions = raw.extractions;
    let alerts = raw.alerts;
    let raw_subscriptions = raw.subscriptions;
    let preferences = raw.preferences;
    let mail_provenance = raw.mail_provenance;

    let corrupted_count = sources
        .iter()
        .filter(|s| s["object_intact"] == json!(false))
        .count();

    let mut occ_by_source: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for occ in occurrences {
        if let Some(sid) = occ["source_id"].as_str() {
            occ_by_source.entry(sid.to_string()).or_default().push(occ);
        }
    }

    let mut facts_by_source: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for fact in facts {
        if let Some(sid) = fact["source_id"].as_str() {
            facts_by_source
                .entry(sid.to_string())
                .or_default()
                .push(fact);
        }
    }

    let mut cands_by_source: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for cand in candidates {
        if let Some(sid) = cand["source_id"].as_str() {
            cands_by_source
                .entry(sid.to_string())
                .or_default()
                .push(cand);
        }
    }

    // Per-currency aggregation in integer cents (zero float rounding drift!)
    #[derive(Default)]
    struct CurrencyAcc {
        total_cents: i64,
        monthly_equiv_cents: i64,
        monthly_equiv_regular_cents: i64,
        yearly_equiv_cents: i64,
        forward_12m_cents: i64,
        recurring_count: usize,
        one_time_count: usize,
        bill_count: usize,
    }
    let mut by_currency: BTreeMap<String, CurrencyAcc> = BTreeMap::new();
    let mut cat_by_currency: BTreeMap<String, BTreeMap<String, (i64, usize)>> = BTreeMap::new();
    let mut acc_by_currency: BTreeMap<String, BTreeMap<String, (i64, usize)>> = BTreeMap::new();
    let mut month_by_currency: BTreeMap<String, BTreeMap<String, i64>> = BTreeMap::new();
    let mut account_set: BTreeSet<String> = BTreeSet::new();
    let mut category_set: BTreeSet<String> = BTreeSet::new();

    #[derive(Default)]
    struct ReimburseAcc {
        pending_cents: i64,
        pending_count: usize,
        submitted_cents: i64,
        submitted_count: usize,
        reimbursed_cents: i64,
        reimbursed_count: usize,
    }
    let mut reimburse_by_currency: BTreeMap<String, ReimburseAcc> = BTreeMap::new();

    struct VendorBillPoint {
        source_id: String,
        date: String,
        recorded_at: i64,
        cents: i64,
        amount_text: String,
        billing_cycle: String,
        account_label: Option<String>,
        plan_name: Option<String>,
        asset_kind: String,
        vendor_display: String,
        subscription_id: Option<String>,
        is_addon_or_prorated: bool,
    }
    let mut vendor_groups: BTreeMap<(String, String), Vec<VendorBillPoint>> = BTreeMap::new();
    // Fallback recurring accumulator ONLY for unlinked recurring sources (e.g. blank vendor).
    #[allow(clippy::type_complexity)]
    let mut latest_unlinked_recurring: BTreeMap<
        (String, String, String, String, String),
        (String, i64, i64),
    > = BTreeMap::new();
    let mut linked_sources_by_sub: BTreeMap<String, Vec<crate::subscriptions::LinkedSourceSummary>> =
        BTreeMap::new();

    let mut asset_subscription = 0usize;
    let mut asset_license = 0usize;
    let mut asset_hardware = 0usize;
    let mut asset_reimbursable = 0usize;
    let mut asset_general = 0usize;
    let mut radar_warranties: Vec<Value> = Vec::new();

    let mut items = Vec::new();
    let mut duplicate_count = 0usize;
    let mut conflict_count = 0usize;
    let mut needs_entry_count = 0usize;
    let mut csv_statement_count = 0usize;
    let mut demo_count = 0usize;

    for src in &sources {
        let source_id = src["source_id"].as_str().unwrap_or("").to_string();
        let src_occs = occ_by_source.get(&source_id).cloned().unwrap_or_default();
        let display_name = src_occs
            .first()
            .and_then(|o| o["display_name"].as_str())
            .unwrap_or("未命名账单")
            .to_string();
        let latest_recorded_at = src_occs
            .iter()
            .filter_map(|o| o["recorded_at"].as_i64())
            .max()
            .unwrap_or(0);
        let duplicate_hits = src_occs
            .iter()
            .filter(|o| o["storage_reused"] == json!(true))
            .count();
        if duplicate_hits > 0 {
            duplicate_count += 1;
        }

        let src_facts = facts_by_source.get(&source_id).cloned().unwrap_or_default();
        let amount_fact = src_facts
            .iter()
            .find(|f| f["fact_type"] == "stated_amount_paid")
            .cloned();
        let period_fact = src_facts
            .iter()
            .find(|f| f["fact_type"] == "stated_service_period")
            .cloned();

        let src_cands = cands_by_source.get(&source_id).cloned().unwrap_or_default();
        let csv_rows: Vec<Value> = src_cands
            .iter()
            .filter(|c| c["kind"] == "csv_transaction")
            .cloned()
            .collect();
        let is_csv_statement = !csv_rows.is_empty();
        if is_csv_statement {
            csv_statement_count += 1;
        }

        let has_amount_conflict = amount_fact.is_none()
            && src_cands.iter().any(|c| {
                matches!(
                    c["value"]["reason"].as_str(),
                    Some("conflicting_amounts" | "conflicting_candidates")
                )
            });
        let has_period_conflict = period_fact.is_none()
            && src_cands
                .iter()
                .any(|c| c["value"]["reason"].as_str() == Some("conflicting_periods"));
        let has_conflict = has_amount_conflict || has_period_conflict;
        let has_credit_or_order_warning = amount_fact.is_none()
            && src_cands.iter().any(|c| {
                matches!(
                    c["kind"].as_str(),
                    Some("credit_note_total" | "unjudged_order_total")
                )
            });

        let active_amount = amount_fact.as_ref().and_then(|f| {
            let amt = f["value"]["amount_text"].as_str()?;
            let cur = f["value"]["currency"].as_str().unwrap_or("USD");
            Some((cur.to_string(), amt.to_string()))
        });
        let needs_manual_entry =
            active_amount.is_none() && !is_csv_statement && !has_credit_or_order_warning;
        if has_conflict {
            conflict_count += 1;
        }
        if needs_manual_entry {
            needs_entry_count += 1;
        }

        let ann = ann_map.get(&source_id);
        let cycle = ann
            .map(|a| a.billing_cycle.as_str())
            .unwrap_or("unknown")
            .to_string();
        let sub_id_opt = ann.and_then(|a| a.subscription_id.clone());
        let is_addon = ann.is_some_and(|a| a.is_addon_or_prorated);
        let raw_asset_kind = ann.map(|a| a.asset_kind.as_str()).unwrap_or("general");
        let is_recurring_cycle = matches!(
            cycle.as_str(),
            "monthly" | "yearly" | "quarterly" | "semi_annual" | "biennial" | "weekly" | "custom"
        );
        let effective_asset_kind =
            if raw_asset_kind == "general" && (is_recurring_cycle || sub_id_opt.is_some()) {
                "subscription"
            } else {
                raw_asset_kind
            };
        let reimburse_status = ann.map(|a| a.reimburse_status.as_str()).unwrap_or("none");

        match effective_asset_kind {
            "subscription" => asset_subscription += 1,
            "license" => asset_license += 1,
            "hardware" => asset_hardware += 1,
            "reimbursable" => asset_reimbursable += 1,
            _ => asset_general += 1,
        }
        if effective_asset_kind != "reimbursable" && reimburse_status != "none" {
            asset_reimbursable += 1;
        }

        if let Some(we) = ann.and_then(|a| a.warranty_end.as_deref()) {
            if let Some(we_days) = parse_iso_days(we) {
                let days_left = we_days - today_days;
                if (0..=60).contains(&days_left) {
                    let v_name = ann
                        .and_then(|a| a.vendor.as_deref())
                        .filter(|s| !s.is_empty())
                        .unwrap_or(&display_name);
                    radar_warranties.push(json!({
                        "kind": "warranty_expiring",
                        "severity": if days_left <= 14 { "danger" } else { "amber" },
                        "vendor": v_name,
                        "warranty_end": we,
                        "days_left": days_left,
                        "source_id": source_id,
                        "label": format!("{v_name} 保修还剩 {days_left} 天"),
                        "detail": format!("保修截止 {we}"),
                    }));
                }
            }
        }

        if let Some(acc) = ann.and_then(|a| a.account_label.as_ref()) {
            if !acc.is_empty() {
                account_set.insert(acc.clone());
            }
        }
        if let Some(cat) = ann.and_then(|a| a.category.as_ref()) {
            if !cat.is_empty() {
                category_set.insert(cat.clone());
            }
        }

        if let Some(ref sid_link) = sub_id_opt {
            let (amt_cents, amt_text_opt, cur_opt) = match &active_amount {
                Some((cur, txt)) => (amount_to_cents(txt), Some(txt.clone()), Some(cur.clone())),
                None => (None, None, None),
            };
            let date_key_link = ann
                .and_then(|a| a.bill_date.as_deref())
                .or_else(|| {
                    period_fact
                        .as_ref()
                        .and_then(|p| p["value"]["period_start"].as_str())
                })
                .unwrap_or("")
                .to_string();
            linked_sources_by_sub
                .entry(sid_link.clone())
                .or_default()
                .push(crate::subscriptions::LinkedSourceSummary {
                    source_id: source_id.clone(),
                    date_key: date_key_link,
                    recorded_at: latest_recorded_at,
                    period_start: period_fact
                        .as_ref()
                        .and_then(|p| p["value"]["period_start"].as_str())
                        .map(str::to_string),
                    period_end: period_fact
                        .as_ref()
                        .and_then(|p| p["value"]["period_end"].as_str())
                        .map(str::to_string),
                    cents: amt_cents,
                    amount_text: amt_text_opt,
                    currency: cur_opt,
                    is_addon_or_prorated: is_addon,
                });
        }

        if let Some((ref cur, ref amt_text)) = active_amount {
            if let Some(cents) = amount_to_cents(amt_text) {
                let acc = by_currency.entry(cur.clone()).or_default();
                acc.total_cents += cents;
                acc.bill_count += 1;
                let date_key_for_rec = ann
                    .and_then(|a| a.bill_date.as_deref())
                    .or_else(|| {
                        period_fact
                            .as_ref()
                            .and_then(|p| p["value"]["period_start"].as_str())
                    })
                    .unwrap_or("")
                    .to_string();
                match cycle.as_str() {
                    "monthly" | "yearly" | "quarterly" | "semi_annual" | "biennial" | "weekly" => {
                        if sub_id_opt.is_none() && !is_addon {
                            let v_key = ann
                                .and_then(|a| a.vendor.as_deref())
                                .map(|s| s.trim().to_lowercase())
                                .filter(|s| !s.is_empty())
                                .unwrap_or_else(|| source_id.clone());
                            let p_key = ann
                                .and_then(|a| a.plan_name.as_deref())
                                .map(|s| s.trim().to_lowercase())
                                .unwrap_or_default();
                            let a_key = ann
                                .and_then(|a| a.account_label.as_deref())
                                .map(|s| s.trim().to_lowercase())
                                .unwrap_or_default();
                            let rec_key = (cur.clone(), v_key, p_key, a_key, cycle.clone());
                            let should_replace = match latest_unlinked_recurring.get(&rec_key) {
                                None => true,
                                Some((prev_date, prev_rec_at, _)) => {
                                    (&date_key_for_rec, latest_recorded_at)
                                        >= (prev_date, *prev_rec_at)
                                }
                            };
                            if should_replace {
                                latest_unlinked_recurring
                                    .insert(rec_key, (date_key_for_rec, latest_recorded_at, cents));
                            }
                        }
                    }
                    "one_time" => {
                        acc.one_time_count += 1;
                    }
                    _ => {}
                }

                // Category breakdown (exact integer cents)
                let cat_label = ann
                    .and_then(|a| a.category.as_deref())
                    .filter(|s| !s.is_empty())
                    .unwrap_or("未分类")
                    .to_string();
                let cat_entry = cat_by_currency
                    .entry(cur.clone())
                    .or_default()
                    .entry(cat_label)
                    .or_insert((0, 0));
                cat_entry.0 += cents;
                cat_entry.1 += 1;

                // Account breakdown (exact integer cents)
                let acc_label = ann
                    .and_then(|a| a.account_label.as_deref())
                    .filter(|s| !s.is_empty())
                    .unwrap_or("未分组")
                    .to_string();
                let acc_entry = acc_by_currency
                    .entry(cur.clone())
                    .or_default()
                    .entry(acc_label)
                    .or_insert((0, 0));
                acc_entry.0 += cents;
                acc_entry.1 += 1;

                // Monthly spend rhythm (YYYY-MM from bill_date or period_start)
                let ym = ann
                    .and_then(|a| a.bill_date.as_deref())
                    .or_else(|| {
                        period_fact
                            .as_ref()
                            .and_then(|p| p["value"]["period_start"].as_str())
                    })
                    .and_then(|d| d.get(0..7))
                    .map(str::to_string);
                if let Some(month_key) = ym {
                    *month_by_currency
                        .entry(cur.clone())
                        .or_default()
                        .entry(month_key)
                        .or_insert(0) += cents;
                }

                // Reimbursement tracking per currency
                if effective_asset_kind == "reimbursable" || reimburse_status != "none" {
                    let racc = reimburse_by_currency.entry(cur.clone()).or_default();
                    match reimburse_status {
                        "submitted" => {
                            racc.submitted_cents += cents;
                            racc.submitted_count += 1;
                        }
                        "reimbursed" => {
                            racc.reimbursed_cents += cents;
                            racc.reimbursed_count += 1;
                        }
                        _ => {
                            racc.pending_cents += cents;
                            racc.pending_count += 1;
                        }
                    }
                }

                // Vendor asset portfolio tracking
                if let Some(v_name) = ann
                    .and_then(|a| a.vendor.as_deref())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    let date_key = ann
                        .and_then(|a| a.bill_date.as_deref())
                        .or_else(|| {
                            period_fact
                                .as_ref()
                                .and_then(|p| p["value"]["period_start"].as_str())
                        })
                        .unwrap_or("")
                        .to_string();
                    vendor_groups
                        .entry((v_name.to_lowercase(), cur.clone()))
                        .or_default()
                        .push(VendorBillPoint {
                            source_id: source_id.clone(),
                            date: date_key,
                            recorded_at: latest_recorded_at,
                            cents,
                            amount_text: amt_text.clone(),
                            billing_cycle: cycle.clone(),
                            account_label: ann.and_then(|a| a.account_label.clone()),
                            plan_name: ann.and_then(|a| a.plan_name.clone()),
                            asset_kind: effective_asset_kind.to_string(),
                            vendor_display: v_name.to_string(),
                            subscription_id: sub_id_opt.clone(),
                            is_addon_or_prorated: is_addon,
                        });
                }
            }
        }

        let annotation_json = match ann {
            Some(a) => json!({
                "vendor": a.vendor,
                "plan_name": a.plan_name,
                "account_label": a.account_label,
                "billing_cycle": a.billing_cycle,
                "category": a.category,
                "bill_date": a.bill_date,
                "notes": a.notes,
                "asset_kind": effective_asset_kind,
                "warranty_end": a.warranty_end,
                "license_key": a.license_key,
                "license_scope": a.license_scope,
                "reimburse_status": a.reimburse_status,
                "subscription_id": a.subscription_id,
                "is_addon_or_prorated": a.is_addon_or_prorated,
                "user_edited": a.user_edited,
                "updated_at": a.updated_at,
            }),
            None => json!({
                "vendor": Value::Null,
                "plan_name": Value::Null,
                "account_label": Value::Null,
                "billing_cycle": "unknown",
                "category": Value::Null,
                "bill_date": Value::Null,
                "notes": Value::Null,
                "asset_kind": effective_asset_kind,
                "warranty_end": Value::Null,
                "license_key": Value::Null,
                "license_scope": Value::Null,
                "reimburse_status": "none",
                "subscription_id": Value::Null,
                "is_addon_or_prorated": false,
                "user_edited": false,
                "updated_at": 0,
            }),
        };

        let is_demo = is_demo_source(&display_name, &src_occs);
        if is_demo {
            demo_count += 1;
        }

        let ext_info = extractions.get(&source_id);
        let extraction_status = ext_info
            .and_then(|e| e.detail["extraction"].as_str())
            .map(str::to_string);
        let extraction_reason = ext_info
            .and_then(|e| e.detail["reason"].as_str())
            .map(str::to_string);
        let outdated_rules = ext_info.is_some_and(|e| e.outdated_rules);
        let extraction_meta = ext_info.map(|e| {
            let mut m = e.detail.as_object().cloned().unwrap_or_default();
            m.entry("rules_version".to_string())
                .or_insert_with(|| json!(e.rules_version));
            m.insert("extractor".into(), json!(e.extractor));
            m.insert("run_status".into(), json!(e.run_status));
            Value::Object(m)
        });

        let csv_prov = parse_csv_provenance(ann.and_then(|a| a.notes.as_deref()));
        let parent_source_id = csv_prov.as_ref().map(|(pid, _)| pid.clone());
        let parent_row_number = csv_prov.as_ref().map(|(_, rn)| *rn);
        let csv_provenance = csv_prov.as_ref().map(|(pid, rn)| {
            json!({
                "parent_source_id": pid,
                "row_number": rn,
            })
        });
        let (mail_account_id, mail_account_label) = match mail_provenance.get(&source_id) {
            Some((aid, lbl)) => (Some(aid.clone()), lbl.clone()),
            None => (None, None),
        };
        let bill_cls = crate::classifier::classify_pending_source(
            &display_name,
            ann.and_then(|a| a.vendor.as_deref()),
            extraction_reason.as_deref(),
            amount_fact.is_some(),
            is_csv_statement,
        );

        items.push(json!({
            "source_id": source_id,
            "object_id": src["object_id"],
            "content_sha256": src["content_sha256"],
            "byte_length": src["byte_length"],
            "media_type": src["media_type"],
            "object_intact": src["object_intact"],
            "display_name": display_name,
            "is_demo": is_demo,
            "latest_recorded_at": latest_recorded_at,
            "occurrence_count": src_occs.len(),
            "duplicate_hits": duplicate_hits,
            "occurrences": src_occs,
            "annotation": annotation_json,
            "subscription_id": sub_id_opt,
            "is_addon_or_prorated": is_addon,
            "mail_account_id": mail_account_id,
            "mail_account_label": mail_account_label,
            "amount_fact": amount_fact,
            "period_fact": period_fact,
            "candidates": src_cands,
            "csv_row_count": csv_rows.len(),
            "extraction_status": extraction_status,
            "extraction_reason": extraction_reason,
            "extraction_meta": extraction_meta,
            "outdated_rules": outdated_rules,
            "non_bill_likely": bill_cls.is_non_bill_likely(),
            "non_bill_reason": bill_cls.reason,
            "parent_source_id": parent_source_id,
            "parent_row_number": parent_row_number,
            "csv_provenance": csv_provenance,
            "status_flags": {
                "has_duplicate": duplicate_hits > 0,
                "has_conflict": has_conflict,
                "has_amount_conflict": has_amount_conflict,
                "has_period_conflict": has_period_conflict,
                "needs_manual_entry": needs_manual_entry,
                "is_csv_statement": is_csv_statement,
                "is_credit_or_order_warning": has_credit_or_order_warning,
            }
        }));
    }

    // Evaluate first-class subscriptions & phased pricing
    let mut evaluated_subs: Vec<crate::subscriptions::EvaluatedSubscription> = raw_subscriptions
        .into_iter()
        .map(|(sub, phases)| {
            let linked = linked_sources_by_sub
                .get(&sub.subscription_id)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            crate::subscriptions::evaluate_subscription(sub, &phases, linked, today_days)
        })
        .collect();
    evaluated_subs.sort_by(|a, b| {
        let rank = |st: &str| match st {
            "trial" => 0u8,
            "active" => 1,
            "cancel_at_period_end" => 2,
            "paused" => 3,
            _ => 4,
        };
        rank(&a.sub.lifecycle_status)
            .cmp(&rank(&b.sub.lifecycle_status))
            .then_with(|| match (&a.next_billing_date, &b.next_billing_date) {
                (Some(da), Some(db)) => da.cmp(db),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            })
            .then_with(|| a.sub.vendor.to_lowercase().cmp(&b.sub.vendor.to_lowercase()))
    });
    let eval_by_sub_id: BTreeMap<String, &crate::subscriptions::EvaluatedSubscription> =
        evaluated_subs
            .iter()
            .map(|ev| (ev.sub.subscription_id.clone(), ev))
            .collect();
    let (radar_trials, radar_stepups, radar_renewals) =
        crate::subscriptions::build_proactive_radar(&evaluated_subs, today_days);

    // Aggregate vendor portfolios + detect phase-aware recurring price drift across chronological bills
    let mut drift_by_source: BTreeMap<String, Value> = BTreeMap::new();
    let mut radar_hikes: Vec<Value> = Vec::new();
    let mut vendor_portfolio_raw: Vec<(String, i64, Value)> = Vec::new();

    for ((_, cur), mut pts) in vendor_groups {
        pts.sort_by(|a, b| a.date.cmp(&b.date).then(a.recorded_at.cmp(&b.recorded_at)));
        let total_cents: i64 = pts.iter().map(|p| p.cents).sum();
        let bill_count = pts.len();
        let vendor_name = pts
            .last()
            .map(|p| p.vendor_display.clone())
            .unwrap_or_default();
        let latest_asset_kind = pts
            .last()
            .map(|p| p.asset_kind.clone())
            .unwrap_or_else(|| "general".into());
        let latest_amount = pts
            .last()
            .map(|p| p.amount_text.clone())
            .unwrap_or_default();
        let latest_date = pts.last().map(|p| p.date.clone()).unwrap_or_default();
        let accounts: Vec<String> = pts
            .iter()
            .filter_map(|p| p.account_label.as_deref())
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();

        // Detect price drift per subscription_id (or fallback (billing_cycle, account_label, plan_name)),
        // skipping addon/prorated one-off charges and planned multi-phase promo/trial transitions.
        let mut subtracks: BTreeMap<(String, String, String), Vec<&VendorBillPoint>> =
            BTreeMap::new();
        for p in &pts {
            if p.is_addon_or_prorated {
                continue;
            }
            if p.subscription_id.is_some()
                || matches!(
                    p.billing_cycle.as_str(),
                    "monthly"
                        | "yearly"
                        | "quarterly"
                        | "semi_annual"
                        | "biennial"
                        | "weekly"
                        | "custom"
                )
            {
                let key = if let Some(ref sid) = p.subscription_id {
                    ("sub".to_string(), sid.clone(), String::new())
                } else {
                    let acc_k = p
                        .account_label
                        .as_deref()
                        .map(|s| s.trim().to_lowercase())
                        .unwrap_or_default();
                    let plan_k = p
                        .plan_name
                        .as_deref()
                        .map(|s| s.trim().to_lowercase())
                        .unwrap_or_default();
                    (p.billing_cycle.clone(), acc_k, plan_k)
                };
                subtracks.entry(key).or_default().push(p);
            }
        }
        let mut price_drift = Value::Null;
        let mut latest_drift_key: Option<(String, i64)> = None;
        for track in subtracks.values() {
            if track.len() < 2 {
                continue;
            }
            let curr = track[track.len() - 1];
            let prev = track[track.len() - 2];
            if curr.cents == prev.cents {
                continue;
            }
            let linked_eval = curr
                .subscription_id
                .as_deref()
                .and_then(|sid| eval_by_sub_id.get(sid).copied());
            let is_planned_stepup = curr.cents > prev.cents
                && linked_eval.is_some_and(|ev| {
                    ev.phases.len() >= 2
                        && ev.expected_amount_on(&curr.date, &cur) == Some(curr.cents)
                });
            if is_planned_stepup {
                continue;
            }

            let diff = curr.cents - prev.cents;
            let direction = if diff > 0 { "up" } else { "down" };
            let (pct_signed, pct_label, is_trial_conversion) = if prev.cents == 0 && curr.cents > 0 {
                (100i64, None, true)
            } else if prev.cents > 0 {
                let pct_abs = ((diff.abs() * 100) + (prev.cents / 2)) / prev.cents;
                let signed = if diff > 0 { pct_abs } else { -pct_abs };
                (signed, Some(pct_abs), false)
            } else {
                continue;
            };
            let drift_obj = json!({
                "direction": direction,
                "prev_text": prev.amount_text,
                "curr_text": curr.amount_text,
                "diff_text": cents_to_text(diff),
                "pct_change": pct_signed,
                "trial_conversion": is_trial_conversion,
                "currency": cur,
                "prev_date": prev.date,
                "curr_date": curr.date,
            });
            drift_by_source.insert(curr.source_id.clone(), drift_obj.clone());
            if direction == "up" {
                let acc_suffix = curr
                    .account_label
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|a| format!("（{a}）"))
                    .unwrap_or_default();
                let label = if is_trial_conversion {
                    format!("{vendor_name}{acc_suffix} 免费试用已转为正式扣费")
                } else {
                    format!(
                        "{vendor_name}{acc_suffix} 涨价 +{}%",
                        pct_label.unwrap_or(0)
                    )
                };
                radar_hikes.push(json!({
                    "kind": "price_hike",
                    "severity": "amber",
                    "vendor": vendor_name,
                    "currency": cur,
                    "pct_change": pct_signed,
                    "trial_conversion": is_trial_conversion,
                    "source_id": curr.source_id,
                    "subscription_id": curr.subscription_id,
                    "label": label,
                    "detail": format!("{} {} → {} {}", cur, prev.amount_text, cur, curr.amount_text),
                }));
            }
            let key = (curr.date.clone(), curr.recorded_at);
            if latest_drift_key.as_ref().is_none_or(|k| key >= *k) {
                latest_drift_key = Some(key);
                price_drift = drift_obj;
            }
        }

        let history: Vec<Value> = pts
            .iter()
            .map(|p| {
                json!({
                    "source_id": p.source_id,
                    "date": p.date,
                    "amount_text": p.amount_text,
                    "cents": p.cents,
                })
            })
            .collect();

        vendor_portfolio_raw.push((
            cur.clone(),
            total_cents,
            json!({
                "vendor": vendor_name,
                "currency": cur,
                "asset_kind": latest_asset_kind,
                "total_cents": total_cents,
                "total_text": cents_to_text(total_cents),
                "bill_count": bill_count,
                "latest_amount_text": latest_amount,
                "latest_date": latest_date,
                "accounts": accounts,
                "price_drift": price_drift,
                "history": history,
            }),
        ));
    }
    vendor_portfolio_raw.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
    let vendor_portfolio: Vec<Value> = vendor_portfolio_raw
        .into_iter()
        .map(|(_, _, v)| v)
        .collect();

    // Attach detected price_drift directly onto the latest bill item for that vendor
    for item in &mut items {
        if let Some(sid) = item["source_id"].as_str() {
            if let Some(drift) = drift_by_source.get(sid) {
                if let Some(obj) = item.as_object_mut() {
                    obj.insert("price_drift".into(), drift.clone());
                }
            }
        }
    }

    let mut radar_reimburse: Vec<Value> = Vec::new();
    let reimburse_summary: Vec<Value> = reimburse_by_currency
        .into_iter()
        .map(|(cur, racc)| {
            let pending_text = cents_to_text(racc.pending_cents);
            let submitted_text = cents_to_text(racc.submitted_cents);
            let reimbursed_text = cents_to_text(racc.reimbursed_cents);
            if racc.pending_count > 0 {
                radar_reimburse.push(json!({
                    "kind": "reimburse_pending",
                    "severity": "emerald",
                    "currency": cur,
                    "pending_text": pending_text,
                    "pending_count": racc.pending_count,
                    "label": format!("待报销 {cur} {pending_text}（{} 笔）", racc.pending_count),
                    "detail": "点击查看并更新报销状态",
                }));
            } else if racc.submitted_count > 0 {
                radar_reimburse.push(json!({
                    "kind": "reimburse_submitted",
                    "severity": "slate",
                    "currency": cur,
                    "submitted_text": submitted_text,
                    "submitted_count": racc.submitted_count,
                    "label": format!("报销审批中 {cur} {submitted_text}（{} 笔）", racc.submitted_count),
                    "detail": "点击跟踪已提交的报销单",
                }));
            }
            json!({
                "currency": cur,
                "pending_cents": racc.pending_cents,
                "pending_text": pending_text,
                "pending_count": racc.pending_count,
                "submitted_cents": racc.submitted_cents,
                "submitted_text": submitted_text,
                "submitted_count": racc.submitted_count,
                "reimbursed_cents": racc.reimbursed_cents,
                "reimbursed_text": reimbursed_text,
                "reimbursed_count": racc.reimbursed_count,
            })
        })
        .collect();

    let mut asset_radar: Vec<Value> = Vec::new();
    if corrupted_count > 0 {
        asset_radar.push(json!({
            "kind": "integrity_error",
            "severity": "danger",
            "corrupted_count": corrupted_count,
            "label": format!("发现 {corrupted_count} 份账单原件缺失或损坏"),
            "detail": "请检查磁盘或从离线备份恢复",
        }));
    }
    asset_radar.extend(radar_trials);
    asset_radar.extend(radar_stepups);
    asset_radar.extend(radar_renewals);
    asset_radar.extend(radar_hikes);
    asset_radar.extend(radar_warranties);
    asset_radar.extend(radar_reimburse);

    // Sort newest first so freshly dropped bills appear immediately at the top
    items.sort_by(|a, b| {
        b["latest_recorded_at"]
            .as_i64()
            .unwrap_or(0)
            .cmp(&a["latest_recorded_at"].as_i64().unwrap_or(0))
    });

    // Fold evaluated first-class recurring subscriptions into per-currency summary
    for ev in &evaluated_subs {
        if !ev.is_counted_in_recurring() {
            continue;
        }
        let Some(cur) = ev
            .upcoming_currency
            .as_deref()
            .or_else(|| ev.phases.first().map(|p| p.currency.as_str()))
        else {
            continue;
        };
        let acc = by_currency.entry(cur.to_string()).or_default();
        acc.recurring_count += 1;
        acc.monthly_equiv_cents += ev.monthly_equiv_current_cents;
        acc.monthly_equiv_regular_cents += ev.monthly_equiv_regular_cents;
        acc.yearly_equiv_cents += ev.forward_12m_cents;
        acc.forward_12m_cents += ev.forward_12m_cents;
    }

    // Fold any unlinked recurring sources (e.g. blank vendor) as fallback
    for ((cur, _, _, _, cycle), (_, _, cents)) in latest_unlinked_recurring {
        if !crate::subscriptions::is_billing_cycle_recurring(&cycle) {
            continue;
        }
        let acc = by_currency.entry(cur).or_default();
        acc.recurring_count += 1;
        let (unit, count) = crate::subscriptions::cadence_from_billing_cycle(&cycle);
        let m = crate::subscriptions::monthly_equiv_cents_for_cadence(cents, unit, count);
        let y = crate::subscriptions::yearly_equiv_cents_for_cadence(cents, unit, count);
        acc.monthly_equiv_cents += m;
        acc.monthly_equiv_regular_cents += m;
        acc.yearly_equiv_cents += y;
        acc.forward_12m_cents += y;
    }

    let summary_by_currency: Vec<Value> = by_currency
        .into_iter()
        .map(|(cur, acc)| {
            json!({
                "currency": cur,
                "total_recorded": cents_to_text(acc.total_cents),
                "monthly_equiv_recurring": cents_to_text(acc.monthly_equiv_cents),
                "monthly_equiv_regular": cents_to_text(acc.monthly_equiv_regular_cents),
                "yearly_equiv_recurring": cents_to_text(acc.yearly_equiv_cents),
                "forward_12m_recurring": cents_to_text(acc.forward_12m_cents),
                "recurring_count": acc.recurring_count,
                "one_time_count": acc.one_time_count,
                "bill_count": acc.bill_count,
            })
        })
        .collect();

    let subscriptions_json: Vec<Value> = evaluated_subs
        .iter()
        .map(crate::subscriptions::EvaluatedSubscription::to_json)
        .collect();

    let categories_json: serde_json::Map<String, Value> = cat_by_currency
        .into_iter()
        .map(|(cur, map)| {
            let mut rows: Vec<(String, i64, usize)> = map
                .into_iter()
                .map(|(k, (cents, cnt))| (k, cents, cnt))
                .collect();
            rows.sort_by_key(|a| std::cmp::Reverse(a.1));
            (
                cur,
                Value::Array(
                    rows.into_iter()
                        .map(|(name, cents, count)| {
                            json!({
                                "name": name,
                                "cents": cents,
                                "amount_text": cents_to_text(cents),
                                "count": count
                            })
                        })
                        .collect(),
                ),
            )
        })
        .collect();

    let accounts_json: serde_json::Map<String, Value> = acc_by_currency
        .into_iter()
        .map(|(cur, map)| {
            let mut rows: Vec<(String, i64, usize)> = map
                .into_iter()
                .map(|(k, (cents, cnt))| (k, cents, cnt))
                .collect();
            rows.sort_by_key(|a| std::cmp::Reverse(a.1));
            (
                cur,
                Value::Array(
                    rows.into_iter()
                        .map(|(name, cents, count)| {
                            json!({
                                "name": name,
                                "cents": cents,
                                "amount_text": cents_to_text(cents),
                                "count": count
                            })
                        })
                        .collect(),
                ),
            )
        })
        .collect();

    let monthly_json: serde_json::Map<String, Value> = month_by_currency
        .into_iter()
        .map(|(cur, map)| {
            (
                cur,
                Value::Array(
                    map.into_iter()
                        .map(|(month, cents)| {
                            json!({
                                "month": month,
                                "cents": cents,
                                "amount_text": cents_to_text(cents)
                            })
                        })
                        .collect(),
                ),
            )
        })
        .collect();

    let ai_config = engine::get_ai_assist_config(&active.path, &auth).unwrap_or_default();

    Ok(json!({
        "ok": true,
        "today": format_epoch_days(today_days),
        "preferences": preferences.to_json(),
        "ai_config": ai_config.to_public_json(),
        "vault": {
            "path": active.path.display().to_string(),
            "name": active.path.file_name().and_then(|n| n.to_str()).unwrap_or("我的账本"),
            "vault_id": active.vault_id,
            "vault_format": active.vault_format,
            "protection": active.protection.map(ProtectionMode::as_meta),
            "encrypted": active.protection == Some(ProtectionMode::Passphrase),
            "source_count": sources.len(),
            "corrupted_count": corrupted_count,
            "duplicate_count": duplicate_count,
            "conflict_count": conflict_count,
            "needs_entry_count": needs_entry_count,
            "csv_statement_count": csv_statement_count,
            "demo_count": demo_count,
            "alerts": alerts,
        },
        "subscriptions": subscriptions_json,
        "summary_by_currency": summary_by_currency,
        "asset_counts": {
            "subscription": asset_subscription,
            "license": asset_license,
            "hardware": asset_hardware,
            "reimbursable": asset_reimbursable,
            "general": asset_general,
        },
        "reimburse_summary": reimburse_summary,
        "vendor_portfolio": vendor_portfolio,
        "asset_radar": asset_radar,
        "analytics": {
            "categories": Value::Object(categories_json),
            "accounts": Value::Object(accounts_json),
            "monthly_trend": Value::Object(monthly_json),
        },
        "accounts": account_set.into_iter().collect::<Vec<_>>(),
        "categories": category_set.into_iter().collect::<Vec<_>>(),
        "items": items,
    }))
}
