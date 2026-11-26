//! First-class subscription plan cadence, phased pricing, forward 12-month
//! cashflow, proactive radar alerts, and phase-aware price-drift helpers.
//!
//! All calculations are deterministic, offline, integer-cent accurate, and
//! strictly preserve SubVault's epistemic honesty boundary:
//! - Plan fields are explicitly user-declared or derived from linked receipts.
//! - Status is NEVER silently flipped by the wall clock; overdue unconfirmed
//!   rhythms are flagged as `is_stale` rather than falsely claiming cancellation.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::store::{PricePhaseRow, SubscriptionRow};

pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (y + if m <= 2 { 1 } else { 0 }, m, d)
}

pub fn parse_iso_ymd(s: &str) -> Option<(i64, i64, i64)> {
    if s.len() != 10 {
        return None;
    }
    let mut parts = s.split('-');
    let y: i64 = parts.next()?.parse().ok()?;
    let m: i64 = parts.next()?.parse().ok()?;
    let d: i64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || y < 1900 || !(1..=12).contains(&m) || d < 1 {
        return None;
    }
    if d > days_in_month(y, m) {
        return None;
    }
    Some((y, m, d))
}

pub fn parse_iso_days(s: &str) -> Option<i64> {
    let (y, m, d) = parse_iso_ymd(s)?;
    Some(days_from_civil(y, m, d))
}

pub fn format_epoch_days(days: i64) -> String {
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

pub fn days_in_month(y: i64, m: i64) -> i64 {
    let is_leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

/// Shift an ISO date by `steps` multiples of `(cadence_unit, cadence_count)`.
/// Always shifts directly from the original anchor so month-end dates (e.g., Jan 31)
/// clamp cleanly to Feb 28 and return to Mar 31 on step 2.
pub fn add_cadence_steps(anchor_iso: &str, unit: &str, count: i64, steps: i64) -> Option<String> {
    let (y, m, d) = parse_iso_ymd(anchor_iso)?;
    let n = count.max(1).checked_mul(steps)?;
    match unit {
        "day" => {
            let base = days_from_civil(y, m, d);
            Some(format_epoch_days(base + n))
        }
        "week" => {
            let base = days_from_civil(y, m, d);
            Some(format_epoch_days(base + n * 7))
        }
        "month" => {
            let total_m = y * 12 + (m - 1) + n;
            let ny = total_m.div_euclid(12);
            let nm = total_m.rem_euclid(12) + 1;
            let nd = d.min(days_in_month(ny, nm));
            Some(format!("{ny:04}-{nm:02}-{nd:02}"))
        }
        "year" => {
            let ny = y + n;
            let nd = d.min(days_in_month(ny, m));
            Some(format!("{ny:04}-{m:02}-{nd:02}"))
        }
        _ => None,
    }
}

pub fn cadence_from_billing_cycle(cycle: &str) -> (&'static str, i64) {
    match cycle {
        "weekly" => ("week", 1),
        "monthly" => ("month", 1),
        "quarterly" => ("month", 3),
        "semi_annual" => ("month", 6),
        "yearly" => ("year", 1),
        "biennial" => ("year", 2),
        _ => ("month", 1),
    }
}

pub fn billing_cycle_from_cadence(unit: &str, count: i64) -> &'static str {
    match (unit, count) {
        ("week", 1) => "weekly",
        ("month", 1) => "monthly",
        ("month", 3) => "quarterly",
        ("month", 6) => "semi_annual",
        ("year", 1) | ("month", 12) => "yearly",
        ("year", 2) | ("month", 24) => "biennial",
        _ => "custom",
    }
}

pub fn is_valid_cadence_unit(unit: &str) -> bool {
    matches!(unit, "day" | "week" | "month" | "year")
}

pub fn is_valid_lifecycle_status(status: &str) -> bool {
    matches!(
        status,
        "active" | "trial" | "paused" | "cancel_at_period_end" | "cancelled" | "unconfirmed"
    )
}

pub fn is_valid_phase_kind(kind: &str) -> bool {
    matches!(kind, "trial" | "promo" | "regular" | "scheduled")
}

pub fn is_billing_cycle_recurring(cycle: &str) -> bool {
    matches!(
        cycle,
        "weekly" | "monthly" | "quarterly" | "semi_annual" | "yearly" | "biennial" | "custom"
    )
}

pub fn amount_to_cents(text: &str) -> Option<i64> {
    let cleaned = text.trim().replace([',', ' '], "");
    if cleaned.is_empty() {
        return None;
    }
    let (neg, rest) = if let Some(r) = cleaned.strip_prefix('-') {
        (true, r)
    } else if let Some(r) = cleaned.strip_prefix('+') {
        (false, r)
    } else {
        (false, cleaned.as_str())
    };
    if rest.is_empty() {
        return None;
    }
    let cents = if let Some((whole, frac)) = rest.split_once('.') {
        if whole.is_empty() || frac.is_empty() || frac.len() > 2 {
            return None;
        }
        if !whole.bytes().all(|b| b.is_ascii_digit()) || !frac.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let w: i64 = whole.parse().ok()?;
        let f_raw: i64 = frac.parse().ok()?;
        let f = if frac.len() == 1 { f_raw * 10 } else { f_raw };
        w.checked_mul(100)?.checked_add(f)?
    } else {
        if !rest.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let w: i64 = rest.parse().ok()?;
        w.checked_mul(100)?
    };
    if neg {
        cents.checked_neg()
    } else {
        Some(cents)
    }
}

pub fn cents_to_text(cents: i64) -> String {
    let abs = cents.abs();
    let sign = if cents < 0 { "-" } else { "" };
    format!("{sign}{}.{:02}", abs / 100, abs % 100)
}

pub fn monthly_equiv_cents_for_cadence(cents: i64, unit: &str, count: i64) -> i64 {
    let n = count.max(1);
    match unit {
        "day" => (cents * 365 + (6 * n)) / (12 * n),
        "week" => (cents * 52 + (6 * n)) / (12 * n),
        "month" => (cents + (n / 2)) / n,
        "year" => (cents + (6 * n)) / (12 * n),
        _ => cents,
    }
}

pub fn yearly_equiv_cents_for_cadence(cents: i64, unit: &str, count: i64) -> i64 {
    let n = count.max(1);
    match unit {
        "day" => (cents * 365 + (n / 2)) / n,
        "week" => (cents * 52 + (n / 2)) / n,
        "month" => (cents * 12 + (n / 2)) / n,
        "year" => (cents + (n / 2)) / n,
        _ => cents * 12,
    }
}

pub fn scale_by_share(cents: i64, ratio: f64) -> i64 {
    let clamped = if ratio.is_finite() && ratio > 0.0 {
        ratio.min(1.0)
    } else {
        1.0
    };
    if (clamped - 1.0).abs() < 1e-9 {
        cents
    } else {
        ((cents as f64) * clamped).round() as i64
    }
}

#[derive(Clone, Debug)]
pub struct ResolvedPhase {
    pub phase_id: String,
    pub phase_order: i64,
    pub phase_kind: String,
    pub amount_cents: i64,
    pub amount_text: String,
    pub currency: String,
    pub starts_on: Option<String>,
    pub ends_on: Option<String>,
    pub cycle_count: Option<u32>,
    pub remaining_cycles: Option<u32>,
}

impl ResolvedPhase {
    pub fn to_json(&self) -> Value {
        json!({
            "phase_id": self.phase_id,
            "phase_order": self.phase_order,
            "phase_kind": self.phase_kind,
            "amount_cents": self.amount_cents,
            "amount_text": self.amount_text,
            "currency": self.currency,
            "starts_on": self.starts_on,
            "ends_on": self.ends_on,
            "cycle_count": self.cycle_count,
            "remaining_cycles": self.remaining_cycles,
        })
    }
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct LinkedSourceSummary {
    pub source_id: String,
    pub date_key: String,
    pub recorded_at: i64,
    pub period_start: Option<String>,
    pub period_end: Option<String>,
    pub currency: Option<String>,
    pub amount_text: Option<String>,
    pub cents: Option<i64>,
    pub is_addon_or_prorated: bool,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct EvaluatedSubscription {
    pub sub: SubscriptionRow,
    pub billing_cycle: String,
    pub phases: Vec<ResolvedPhase>,
    pub current_phase: Option<ResolvedPhase>,
    pub next_phase: Option<ResolvedPhase>,
    pub phase_transition_date: Option<String>,
    pub next_billing_date: Option<String>,
    pub days_until_next: Option<i64>,
    pub cycle_progress_pct: Option<i64>,
    pub upcoming_amount_cents: i64,
    pub upcoming_amount_text: String,
    pub upcoming_currency: Option<String>,
    pub monthly_equiv_current_cents: i64,
    pub monthly_equiv_regular_cents: i64,
    pub yearly_equiv_current_cents: i64,
    pub forward_12m_cents: i64,
    pub linked_source_ids: Vec<String>,
    pub latest_source_id: Option<String>,
    pub is_stale: bool,
}

impl EvaluatedSubscription {
    /// Expected scheduled bill amount (full bill, before personal share) on `bill_date`,
    /// if the subscription has an explicit multi-phase or single-phase schedule covering that date.
    pub fn expected_amount_on(&self, bill_date: &str, currency: &str) -> Option<i64> {
        let p = find_phase_for_date(&self.phases, bill_date)?;
        if p.currency.eq_ignore_ascii_case(currency) {
            Some(p.amount_cents)
        } else {
            None
        }
    }

    pub fn is_counted_in_recurring(&self) -> bool {
        !matches!(self.sub.lifecycle_status.as_str(), "cancelled" | "paused")
    }

    pub fn to_json(&self) -> Value {
        json!({
            "subscription_id": self.sub.subscription_id,
            "vendor": self.sub.vendor,
            "plan_name": self.sub.plan_name,
            "account_label": self.sub.account_label,
            "category": self.sub.category,
            "cadence_unit": self.sub.cadence_unit,
            "cadence_count": self.sub.cadence_count,
            "billing_cycle": self.billing_cycle,
            "auto_renew": self.sub.auto_renew,
            "lifecycle_status": self.sub.lifecycle_status,
            "cancel_effective_date": self.sub.cancel_effective_date,
            "commitment_end_date": self.sub.commitment_end_date,
            "anchor_date": self.sub.anchor_date,
            "next_billing_date_override": self.sub.next_billing_date_override,
            "next_billing_date": self.next_billing_date,
            "days_until_next": self.days_until_next,
            "cycle_progress_pct": self.cycle_progress_pct,
            "personal_share_ratio": self.sub.personal_share_ratio,
            "notes": self.sub.notes,
            "user_edited": self.sub.user_edited,
            "updated_at": self.sub.updated_at,
            "phases": self.phases.iter().map(ResolvedPhase::to_json).collect::<Vec<_>>(),
            "current_phase": self.current_phase.as_ref().map(ResolvedPhase::to_json),
            "next_phase": self.next_phase.as_ref().map(ResolvedPhase::to_json),
            "phase_transition_date": self.phase_transition_date,
            "upcoming_amount_cents": self.upcoming_amount_cents,
            "upcoming_amount_text": self.upcoming_amount_text,
            "upcoming_currency": self.upcoming_currency,
            "monthly_equiv_current_cents": self.monthly_equiv_current_cents,
            "monthly_equiv_current_text": cents_to_text(self.monthly_equiv_current_cents),
            "monthly_equiv_regular_cents": self.monthly_equiv_regular_cents,
            "monthly_equiv_regular_text": cents_to_text(self.monthly_equiv_regular_cents),
            "forward_12m_cents": self.forward_12m_cents,
            "forward_12m_text": cents_to_text(self.forward_12m_cents),
            "linked_source_ids": self.linked_source_ids,
            "latest_source_id": self.latest_source_id,
            "is_stale": self.is_stale,
        })
    }
}

fn find_phase_for_date<'a>(phases: &'a [ResolvedPhase], date_iso: &str) -> Option<&'a ResolvedPhase> {
    if phases.is_empty() {
        return None;
    }
    for p in phases {
        let after_start = p
            .starts_on
            .as_deref()
            .is_none_or(|s| date_iso >= s);
        let before_end = p
            .ends_on
            .as_deref()
            .is_none_or(|e| date_iso < e);
        if after_start && before_end {
            return Some(p);
        }
    }
    // If date is before the first phase start, pick first; if past all ends, pick last open/regular
    if let Some(first_start) = phases[0].starts_on.as_deref() {
        if date_iso < first_start {
            return Some(&phases[0]);
        }
    }
    phases.last()
}

fn resolve_phases(
    raw_phases: &[PricePhaseRow],
    anchor_date: Option<&str>,
    unit: &str,
    count: i64,
    next_billing_date: Option<&str>,
    schedule_series: Option<(&str, i64)>,
    today_iso: &str,
) -> Vec<ResolvedPhase> {
    let mut sorted = raw_phases.to_vec();
    sorted.sort_by_key(|p| p.phase_order);
    let mut resolved = Vec::with_capacity(sorted.len());
    let mut cursor: Option<String> = anchor_date.map(str::to_string);

    for (idx, p) in sorted.into_iter().enumerate() {
        let starts_on = p.starts_on.clone().or_else(|| cursor.clone());
        let ends_on = if p.ends_on.is_some() {
            p.ends_on.clone()
        } else if let (Some(c), Some(s)) = (p.cycle_count, starts_on.as_deref()) {
            if c > 0 {
                add_cadence_steps(s, unit, count, i64::from(c))
            } else {
                None
            }
        } else {
            None
        };
        if let Some(ref e) = ends_on {
            cursor = Some(e.clone());
        }
        let amount_cents = amount_to_cents(&p.amount_text).unwrap_or(0);
        let remaining_cycles = match (ends_on.as_deref(), next_billing_date) {
            (Some(end), Some(nbd)) if end > today_iso => {
                // Count scheduled billing events starting from `nbd` that fall within `[starts_on, end)`
                let (base_iso, start_step) = schedule_series.unwrap_or((nbd, 0));
                let mut rem = 0u32;
                let mut offset = 0i64;
                while offset < 600 {
                    let Some(d) = add_cadence_steps(base_iso, unit, count, start_step + offset)
                    else {
                        break;
                    };
                    if d.as_str() >= end {
                        break;
                    }
                    if starts_on.as_deref().is_none_or(|s| d.as_str() >= s) {
                        rem += 1;
                    }
                    offset += 1;
                }
                Some(rem)
            }
            (Some(_), _) => Some(0),
            (None, _) => None,
        };
        resolved.push(ResolvedPhase {
            phase_id: p.phase_id,
            phase_order: idx as i64,
            phase_kind: p.phase_kind,
            amount_cents,
            amount_text: cents_to_text(amount_cents),
            currency: p.currency,
            starts_on,
            ends_on,
            cycle_count: p.cycle_count,
            remaining_cycles,
        });
    }
    resolved
}

pub fn evaluate_subscription(
    sub: SubscriptionRow,
    raw_phases: &[PricePhaseRow],
    linked: &[LinkedSourceSummary],
    today_days: i64,
) -> EvaluatedSubscription {
    let today_iso = format_epoch_days(today_days);
    let unit = if is_valid_cadence_unit(&sub.cadence_unit) {
        sub.cadence_unit.as_str()
    } else {
        "month"
    };
    let count = sub.cadence_count.max(1);
    let billing_cycle = billing_cycle_from_cadence(unit, count).to_string();

    // Sort linked sources newest first (date_key DESC, recorded_at DESC)
    let mut sorted_links: Vec<&LinkedSourceSummary> = linked.iter().collect();
    sorted_links.sort_by(|a, b| {
        b.date_key
            .cmp(&a.date_key)
            .then(b.recorded_at.cmp(&a.recorded_at))
            .then(b.source_id.cmp(&a.source_id))
    });
    let linked_source_ids: Vec<String> = sorted_links.iter().map(|l| l.source_id.clone()).collect();
    let latest_regular_link = sorted_links
        .iter()
        .copied()
        .find(|l| !l.is_addon_or_prorated)
        .or_else(|| sorted_links.first().copied());
    let latest_source_id = latest_regular_link.map(|l| l.source_id.clone());

    let effective_anchor = sub
        .anchor_date
        .as_deref()
        .filter(|s| parse_iso_days(s).is_some())
        .map(str::to_string)
        .or_else(|| {
            latest_regular_link
                .and_then(|l| {
                    if !l.date_key.is_empty() && parse_iso_days(&l.date_key).is_some() {
                        Some(l.date_key.clone())
                    } else {
                        l.period_start.clone()
                    }
                })
        });

    // Compute next_billing_date (Day-0 & month-end safe)
    let mut is_stale = false;
    let (next_billing_date, days_until_next, cycle_progress_pct, schedule_series) =
        if matches!(sub.lifecycle_status.as_str(), "cancelled" | "paused") {
            (None, None, None, None)
        } else if let Some(ov) = sub
            .next_billing_date_override
            .as_deref()
            .filter(|s| parse_iso_days(s).is_some())
        {
            let mut date = ov.to_string();
            let mut steps = 0i64;
            while date < today_iso && steps < 600 {
                steps += 1;
                match add_cadence_steps(ov, unit, count, steps) {
                    Some(next) => date = next,
                    None => break,
                }
            }
            if steps > 2 {
                is_stale = true;
            }
            let d_next = parse_iso_days(&date).unwrap_or(today_days);
            let days_left = d_next - today_days;
            let prev_iso = add_cadence_steps(ov, unit, count, steps - 1)
                .unwrap_or_else(|| date.clone());
            let prev_days = parse_iso_days(&prev_iso).unwrap_or(d_next - 30);
            let span = (d_next - prev_days).max(1);
            let pct = (((span - days_left) * 100) / span).clamp(0, 100);
            (
                Some(date),
                Some(days_left),
                Some(pct),
                Some((ov.to_string(), steps)),
            )
        } else if let Some(link) = latest_regular_link.filter(|l| {
            l.period_end
                .as_deref()
                .is_some_and(|pe| parse_iso_days(pe).is_some())
        }) {
            let pe = link.period_end.as_deref().unwrap();
            let pe_days = parse_iso_days(pe).unwrap();
            let ps = link.period_start.as_deref();
            let renewal_anchor = if ps.is_some_and(|s| parse_iso_days(s).is_some_and(|sd| sd <= pe_days))
            {
                format_epoch_days(pe_days + 1)
            } else {
                pe.to_string()
            };
            let mut date = renewal_anchor.clone();
            let mut steps = 0i64;
            while date < today_iso && steps < 600 {
                steps += 1;
                match add_cadence_steps(&renewal_anchor, unit, count, steps) {
                    Some(next) => date = next,
                    None => break,
                }
            }
            if steps > 2 {
                is_stale = true;
            }
            let d_next = parse_iso_days(&date).unwrap_or(today_days);
            let days_left = d_next - today_days;
            let prev_iso = if steps == 0 {
                ps.map(str::to_string)
                    .or_else(|| add_cadence_steps(&renewal_anchor, unit, count, -1))
                    .unwrap_or_else(|| date.clone())
            } else {
                add_cadence_steps(&renewal_anchor, unit, count, steps - 1)
                    .unwrap_or_else(|| date.clone())
            };
            let prev_days = parse_iso_days(&prev_iso).unwrap_or(d_next - 30);
            let span = (d_next - prev_days).max(1);
            let pct = (((span - days_left) * 100) / span).clamp(0, 100);
            (
                Some(date),
                Some(days_left),
                Some(pct),
                Some((renewal_anchor, steps)),
            )
        } else if let Some(ref anchor) = effective_anchor {
            // Anchor is bill_date / start date (already paid on anchor when anchor <= today).
            // Fixing Day-0 bug: when anchor == today, next charge is anchor + 1 cycle!
            let mut steps = if anchor.as_str() > today_iso.as_str() {
                0i64
            } else {
                1i64
            };
            let mut date = if steps == 0 {
                anchor.clone()
            } else {
                add_cadence_steps(anchor, unit, count, 1).unwrap_or_else(|| anchor.clone())
            };
            while date < today_iso && steps < 600 {
                steps += 1;
                match add_cadence_steps(anchor, unit, count, steps) {
                    Some(next) => date = next,
                    None => break,
                }
            }
            if steps > 3 {
                is_stale = true;
            }
            let d_next = parse_iso_days(&date).unwrap_or(today_days);
            let days_left = d_next - today_days;
            let prev_iso = if steps == 1 {
                anchor.clone()
            } else {
                add_cadence_steps(anchor, unit, count, steps - 1)
                    .unwrap_or_else(|| anchor.clone())
            };
            let prev_days = parse_iso_days(&prev_iso).unwrap_or(d_next - 30);
            let span = (d_next - prev_days).max(1);
            let pct = (((span - days_left) * 100) / span).clamp(0, 100);
            (
                Some(date),
                Some(days_left),
                Some(pct),
                Some((anchor.clone(), steps)),
            )
        } else {
            (None, None, None, None)
        };

    // Build effective phases (fallback to latest linked bill if no explicit phases saved)
    let schedule_ref = schedule_series.as_ref().map(|(a, s)| (a.as_str(), *s));
    let mut phases = resolve_phases(
        raw_phases,
        effective_anchor.as_deref(),
        unit,
        count,
        next_billing_date.as_deref(),
        schedule_ref,
        &today_iso,
    );
    if phases.is_empty() {
        if let Some(link) = latest_regular_link {
            if let (Some(cur), Some(cents)) = (link.currency.as_ref(), link.cents) {
                phases.push(ResolvedPhase {
                    phase_id: format!("sph_derived_{}", sub.subscription_id),
                    phase_order: 0,
                    phase_kind: if cents == 0 {
                        "trial".to_string()
                    } else {
                        "regular".to_string()
                    },
                    amount_cents: cents,
                    amount_text: cents_to_text(cents),
                    currency: cur.clone(),
                    starts_on: effective_anchor.clone(),
                    ends_on: None,
                    cycle_count: None,
                    remaining_cycles: None,
                });
            }
        }
    }

    let current_phase = find_phase_for_date(&phases, &today_iso).cloned();
    let next_phase = current_phase.as_ref().and_then(|cp| {
        phases
            .iter()
            .find(|p| p.phase_order > cp.phase_order)
            .cloned()
    });
    let phase_transition_date = current_phase
        .as_ref()
        .and_then(|cp| cp.ends_on.clone())
        .or_else(|| next_phase.as_ref().and_then(|np| np.starts_on.clone()));

    // Upcoming bill amount (on next_billing_date, full bill amount before share split)
    let upcoming_phase = next_billing_date
        .as_deref()
        .and_then(|nbd| find_phase_for_date(&phases, nbd))
        .or(current_phase.as_ref());
    let upcoming_amount_cents = upcoming_phase.map_or(0, |p| p.amount_cents);
    let upcoming_amount_text = cents_to_text(upcoming_amount_cents);
    let upcoming_currency = upcoming_phase.map(|p| p.currency.clone());

    let regular_phase = phases
        .iter()
        .rev()
        .find(|p| p.phase_kind == "regular")
        .or_else(|| phases.last());

    let share = sub.personal_share_ratio;
    let counted = !matches!(sub.lifecycle_status.as_str(), "cancelled" | "paused");

    let (monthly_equiv_current_cents, yearly_equiv_current_cents, monthly_equiv_regular_cents) =
        if !counted {
            (0, 0, 0)
        } else {
            let cur_base = current_phase.as_ref().map_or(0, |p| p.amount_cents);
            let reg_base = regular_phase.map_or(cur_base, |p| p.amount_cents);
            let cur_m = scale_by_share(
                monthly_equiv_cents_for_cadence(cur_base, unit, count),
                share,
            );
            let cur_y = scale_by_share(
                yearly_equiv_cents_for_cadence(cur_base, unit, count),
                share,
            );
            let reg_m = if sub.auto_renew {
                scale_by_share(
                    monthly_equiv_cents_for_cadence(reg_base, unit, count),
                    share,
                )
            } else {
                cur_m
            };
            (cur_m, cur_y, reg_m)
        };

    // Exact 12-month forward phased cashflow (personal share adjusted)
    let forward_12m_cents = if !counted {
        0
    } else if !sub.auto_renew {
        // Non-auto-renewing pass: do not project future renewals.
        // Only count a single scheduled bill if anchor_date is strictly in the future (> today).
        if effective_anchor
            .as_deref()
            .is_some_and(|a| a > today_iso.as_str())
        {
            if let Some(nbd) = next_billing_date.as_deref() {
                let amt = find_phase_for_date(&phases, nbd).map_or(0, |p| p.amount_cents);
                scale_by_share(amt, share)
            } else {
                0
            }
        } else {
            0
        }
    } else if sub.lifecycle_status == "cancel_at_period_end" {
        // Cancelled at end of current paid period: only charges strictly before cancel_effective_date
        match (
            next_billing_date.as_deref(),
            sub.cancel_effective_date.as_deref(),
        ) {
            (Some(nbd), Some(cancel_eff)) if nbd < cancel_eff => {
                let horizon = add_cadence_steps(nbd, "year", 1, 1)
                    .unwrap_or_else(|| format_epoch_days(today_days + 365));
                let cutoff = if cancel_eff < horizon.as_str() {
                    cancel_eff
                } else {
                    horizon.as_str()
                };
                let (base_iso, base_step) = schedule_ref.unwrap_or((nbd, 0));
                simulate_forward_cashflow(base_iso, base_step, cutoff, unit, count, &phases, share)
            }
            _ => 0,
        }
    } else if let Some(nbd) = next_billing_date.as_deref() {
        let horizon = add_cadence_steps(nbd, "year", 1, 1)
            .unwrap_or_else(|| format_epoch_days(today_days + 365));
        let (base_iso, base_step) = schedule_ref.unwrap_or((nbd, 0));
        simulate_forward_cashflow(base_iso, base_step, &horizon, unit, count, &phases, share)
    } else {
        yearly_equiv_current_cents
    };

    EvaluatedSubscription {
        sub,
        billing_cycle,
        phases,
        current_phase,
        next_phase,
        phase_transition_date,
        next_billing_date,
        days_until_next,
        cycle_progress_pct,
        upcoming_amount_cents,
        upcoming_amount_text,
        upcoming_currency,
        monthly_equiv_current_cents,
        monthly_equiv_regular_cents,
        yearly_equiv_current_cents,
        forward_12m_cents,
        linked_source_ids,
        latest_source_id,
        is_stale,
    }
}

fn simulate_forward_cashflow(
    base_anchor_iso: &str,
    start_step: i64,
    exclusive_end_iso: &str,
    unit: &str,
    count: i64,
    phases: &[ResolvedPhase],
    share_ratio: f64,
) -> i64 {
    if phases.is_empty() {
        return 0;
    }
    let mut total = 0i64;
    let mut offset = 0i64;
    while offset < 400 {
        let Some(charge_date) = add_cadence_steps(base_anchor_iso, unit, count, start_step + offset)
        else {
            break;
        };
        if charge_date.as_str() >= exclusive_end_iso {
            break;
        }
        if let Some(p) = find_phase_for_date(phases, &charge_date) {
            total += scale_by_share(p.amount_cents, share_ratio);
        }
        offset += 1;
    }
    total
}

/// Generate proactive radar entries (`trial_expiring`, `promo_stepup`, `upcoming_renewal`)
/// from evaluated first-class subscriptions.
pub fn build_proactive_radar(
    evaluated: &[EvaluatedSubscription],
    today_days: i64,
) -> (Vec<Value>, Vec<Value>, Vec<Value>) {
    let mut radar_trials: Vec<Value> = Vec::new();
    let mut radar_stepups: Vec<Value> = Vec::new();
    let mut radar_renewals: Vec<Value> = Vec::new();

    for ev in evaluated {
        if matches!(ev.sub.lifecycle_status.as_str(), "cancelled" | "paused") {
            continue;
        }
        let vendor = &ev.sub.vendor;
        let acc_suffix = ev
            .sub
            .account_label
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|a| format!("（{a}）"))
            .unwrap_or_default();
        let mut emitted_trial = false;

        // 1. Trial expiration (next 0..=7 days)
        if let (Some(cp), Some(tdate)) = (ev.current_phase.as_ref(), ev.phase_transition_date.as_deref()) {
            if cp.phase_kind == "trial" || ev.sub.lifecycle_status == "trial" {
                if let Some(t_days) = parse_iso_days(tdate) {
                    let days_left = t_days - today_days;
                    if (0..=7).contains(&days_left) {
                        let next_cur = ev
                            .next_phase
                            .as_ref()
                            .map(|np| np.currency.as_str())
                            .unwrap_or(cp.currency.as_str());
                        let next_amt = ev
                            .next_phase
                            .as_ref()
                            .map(|np| np.amount_text.as_str())
                            .unwrap_or("0.00");
                        let label = if days_left == 0 {
                            format!("{vendor}{acc_suffix} 试用期今天结束")
                        } else {
                            format!("{vendor}{acc_suffix} 试用期还剩 {days_left} 天")
                        };
                        let detail = if ev.next_phase.is_some() {
                            format!("{tdate} 起将转为 {next_cur} {next_amt}")
                        } else {
                            format!("试用截止 {tdate}")
                        };
                        radar_trials.push(json!({
                            "kind": "trial_expiring",
                            "severity": if days_left <= 2 { "danger" } else { "amber" },
                            "subscription_id": ev.sub.subscription_id,
                            "source_id": ev.latest_source_id,
                            "vendor": vendor,
                            "currency": next_cur,
                            "next_amount_text": next_amt,
                            "transition_date": tdate,
                            "days_left": days_left,
                            "label": label,
                            "detail": detail,
                        }));
                        emitted_trial = true;
                    }
                }
            }
        }

        // 2. Promo step-up (next 0..=14 days before promo transitions to higher regular price)
        if !emitted_trial && ev.sub.auto_renew {
            if let (Some(cp), Some(np), Some(tdate)) = (
                ev.current_phase.as_ref(),
                ev.next_phase.as_ref(),
                ev.phase_transition_date.as_deref(),
            ) {
                if cp.phase_kind == "promo" && np.amount_cents > cp.amount_cents {
                    if let Some(t_days) = parse_iso_days(tdate) {
                        let days_left = t_days - today_days;
                        if (0..=14).contains(&days_left) {
                            let label = if days_left == 0 {
                                format!("{vendor}{acc_suffix} 优惠今天到期，将恢复原价")
                            } else {
                                format!("{vendor}{acc_suffix} 优惠剩 {days_left} 天，即将恢复原价")
                            };
                            radar_stepups.push(json!({
                                "kind": "promo_stepup",
                                "severity": if days_left <= 7 { "amber" } else { "slate" },
                                "subscription_id": ev.sub.subscription_id,
                                "source_id": ev.latest_source_id,
                                "vendor": vendor,
                                "currency": np.currency,
                                "current_amount_text": cp.amount_text,
                                "next_amount_text": np.amount_text,
                                "transition_date": tdate,
                                "days_left": days_left,
                                "label": label,
                                "detail": format!(
                                    "{tdate} 起 {} {} → {} {}",
                                    cp.currency, cp.amount_text, np.currency, np.amount_text
                                ),
                            }));
                        }
                    }
                }
            }
        }

        // 3. Upcoming renewal (next 0..=7 days for active/trial/unconfirmed subscriptions, not cancel_at_period_end)
        if !emitted_trial
            && ev.sub.lifecycle_status != "cancel_at_period_end"
            && !ev.is_stale
        {
            if let (Some(nbd), Some(days_left)) = (ev.next_billing_date.as_deref(), ev.days_until_next) {
                if (0..=7).contains(&days_left) {
                    let cur = ev.upcoming_currency.as_deref().unwrap_or("CNY");
                    let amt = ev.upcoming_amount_text.as_str();
                    let action_word = if ev.sub.auto_renew { "续费" } else { "到期" };
                    let label = if days_left == 0 {
                        format!("{vendor}{acc_suffix} 今天{action_word} {cur} {amt}")
                    } else {
                        format!("{vendor}{acc_suffix} {days_left} 天后{action_word} {cur} {amt}")
                    };
                    let detail = if ev.sub.auto_renew {
                        format!("预计 {nbd} 自动续费")
                    } else {
                        format!("{nbd} 到期（未开启自动续费）")
                    };
                    radar_renewals.push(json!({
                        "kind": "upcoming_renewal",
                        "severity": if days_left <= 3 { "amber" } else { "slate" },
                        "subscription_id": ev.sub.subscription_id,
                        "source_id": ev.latest_source_id,
                        "vendor": vendor,
                        "currency": cur,
                        "amount_text": amt,
                        "next_billing_date": nbd,
                        "days_left": days_left,
                        "auto_renew": ev.sub.auto_renew,
                        "label": label,
                        "detail": detail,
                    }));
                }
            }
        }
    }

    radar_trials.sort_by_key(|v| v["days_left"].as_i64().unwrap_or(999));
    radar_stepups.sort_by_key(|v| v["days_left"].as_i64().unwrap_or(999));
    radar_renewals.sort_by_key(|v| v["days_left"].as_i64().unwrap_or(999));
    (radar_trials, radar_stepups, radar_renewals)
}

/// Build lookup map from `subscription_id -> &EvaluatedSubscription`
#[allow(dead_code)]
pub fn index_evaluated(list: &[EvaluatedSubscription]) -> BTreeMap<&str, &EvaluatedSubscription> {
    list.iter()
        .map(|ev| (ev.sub.subscription_id.as_str(), ev))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_sub(anchor: &str, unit: &str, count: i64) -> SubscriptionRow {
        SubscriptionRow {
            subscription_id: "sub_test1".into(),
            vendor: "TestApp".into(),
            plan_name: Some("Pro".into()),
            account_label: Some("个人".into()),
            category: Some("AI 工具".into()),
            cadence_unit: unit.into(),
            cadence_count: count,
            auto_renew: true,
            lifecycle_status: "active".into(),
            cancel_effective_date: None,
            commitment_end_date: None,
            anchor_date: Some(anchor.into()),
            next_billing_date_override: None,
            personal_share_ratio: 1.0,
            notes: None,
            user_edited: true,
            created_at: 1,
            updated_at: 1,
        }
    }

    #[test]
    fn day0_manual_entry_points_to_next_cycle_not_today() {
        let today = parse_iso_days("2026-11-26").unwrap();
        let sub = mk_sub("2026-11-26", "month", 1);
        let phases = vec![PricePhaseRow {
            phase_id: "sph_1".into(),
            subscription_id: "sub_test1".into(),
            phase_order: 0,
            phase_kind: "regular".into(),
            amount_text: "20.00".into(),
            currency: "USD".into(),
            starts_on: Some("2026-11-26".into()),
            ends_on: None,
            cycle_count: None,
            created_at: 1,
        }];
        let ev = evaluate_subscription(sub, &phases, &[], today);
        assert_eq!(ev.next_billing_date.as_deref(), Some("2026-12-26"));
        assert_eq!(ev.days_until_next, Some(30));
        assert_eq!(ev.cycle_progress_pct, Some(0));
        assert!(!ev.is_stale);
        assert_eq!(ev.forward_12m_cents, 24000);
    }

    #[test]
    fn month_end_shift_preserves_anchor_day() {
        assert_eq!(
            add_cadence_steps("2026-01-31", "month", 1, 1).as_deref(),
            Some("2026-02-28")
        );
        assert_eq!(
            add_cadence_steps("2026-01-31", "month", 1, 2).as_deref(),
            Some("2026-03-31")
        );
    }

    #[test]
    fn promo_3_months_then_regular_computes_exact_phased_cashflow_and_radar() {
        let today = parse_iso_days("2026-11-26").unwrap();
        let sub = mk_sub("2026-11-26", "month", 1);
        let phases = vec![
            PricePhaseRow {
                phase_id: "sph_promo".into(),
                subscription_id: "sub_test1".into(),
                phase_order: 0,
                phase_kind: "promo".into(),
                amount_text: "15.00".into(),
                currency: "CNY".into(),
                starts_on: Some("2026-11-26".into()),
                ends_on: None,
                cycle_count: Some(3),
                created_at: 1,
            },
            PricePhaseRow {
                phase_id: "sph_reg".into(),
                subscription_id: "sub_test1".into(),
                phase_order: 1,
                phase_kind: "regular".into(),
                amount_text: "45.00".into(),
                currency: "CNY".into(),
                starts_on: None,
                ends_on: None,
                cycle_count: None,
                created_at: 1,
            },
        ];
        let ev = evaluate_subscription(sub, &phases, &[], today);
        assert_eq!(ev.phase_transition_date.as_deref(), Some("2027-02-26"));
        assert_eq!(ev.current_phase.as_ref().unwrap().remaining_cycles, Some(2));
        assert_eq!(ev.monthly_equiv_current_cents, 1500);
        assert_eq!(ev.monthly_equiv_regular_cents, 4500);
        // Upcoming 12 charges: Dec 26 (15), Jan 26 (15), Feb 26..Nov 26 (10 * 45) = 480.00
        assert_eq!(ev.forward_12m_cents, 48000);

        // 10 days before step-up -> triggers promo_stepup radar!
        let near_stepup = parse_iso_days("2027-02-16").unwrap();
        let ev_near = evaluate_subscription(ev.sub.clone(), &phases, &[], near_stepup);
        let (_, stepups, _) = build_proactive_radar(&[ev_near], near_stepup);
        assert_eq!(stepups.len(), 1);
        assert_eq!(stepups[0]["kind"], "promo_stepup");
        assert_eq!(stepups[0]["days_left"], 10);
    }

    #[test]
    fn cancelled_and_personal_share_scale_totals_accurately() {
        let today = parse_iso_days("2026-11-26").unwrap();
        let mut sub = mk_sub("2026-11-01", "month", 1);
        sub.personal_share_ratio = 0.25; // 4-way family split
        let phases = vec![PricePhaseRow {
            phase_id: "sph_1".into(),
            subscription_id: "sub_test1".into(),
            phase_order: 0,
            phase_kind: "regular".into(),
            amount_text: "68.00".into(),
            currency: "CNY".into(),
            starts_on: Some("2026-11-01".into()),
            ends_on: None,
            cycle_count: None,
            created_at: 1,
        }];
        let ev = evaluate_subscription(sub.clone(), &phases, &[], today);
        assert_eq!(ev.upcoming_amount_cents, 6800);
        assert_eq!(ev.monthly_equiv_current_cents, 1700);
        assert_eq!(ev.forward_12m_cents, 20400);

        sub.lifecycle_status = "cancelled".into();
        let ev_c = evaluate_subscription(sub, &phases, &[], today);
        assert_eq!(ev_c.monthly_equiv_current_cents, 0);
        assert_eq!(ev_c.forward_12m_cents, 0);
        assert!(ev_c.next_billing_date.is_none());
    }

    #[test]
    fn inclusive_period_end_anchors_renewal_on_next_day_without_month_end_drift() {
        let mut sub = mk_sub("2026-11-01", "month", 1);
        sub.next_billing_date_override = None;
        let phases = vec![PricePhaseRow {
            phase_id: "sph_1".into(),
            subscription_id: "sub_test1".into(),
            phase_order: 0,
            phase_kind: "regular".into(),
            amount_text: "20.00".into(),
            currency: "USD".into(),
            starts_on: Some("2026-11-01".into()),
            ends_on: None,
            cycle_count: None,
            created_at: 1,
        }];
        let linked = vec![LinkedSourceSummary {
            source_id: "src_1".into(),
            date_key: "2026-11-01".into(),
            recorded_at: 100,
            period_start: Some("2026-11-01".into()),
            period_end: Some("2026-11-30".into()),
            currency: Some("USD".into()),
            amount_text: Some("20.00".into()),
            cents: Some(2000),
            is_addon_or_prorated: false,
        }];

        // Mid-November: renewal anchor is Dec 1 (NOT Nov 30!)
        let mid_nov = parse_iso_days("2026-11-15").unwrap();
        let ev1 = evaluate_subscription(sub.clone(), &phases, &linked, mid_nov);
        assert_eq!(ev1.next_billing_date.as_deref(), Some("2026-12-01"));
        assert_eq!(ev1.days_until_next, Some(16));
        assert!(ev1.to_json()["next_billing_date_override"].is_null());

        // Mid-December (step +1): renewal advances cleanly to Jan 1 (NOT Dec 30!)
        let mid_dec = parse_iso_days("2026-12-05").unwrap();
        let ev2 = evaluate_subscription(sub, &phases, &linked, mid_dec);
        assert_eq!(ev2.next_billing_date.as_deref(), Some("2027-01-01"));
    }

    #[test]
    fn non_auto_renew_pass_projects_zero_future_renewals_unless_future_anchor() {
        let today = parse_iso_days("2026-11-26").unwrap();
        let mut sub = mk_sub("2026-11-01", "month", 1);
        sub.auto_renew = false;
        let phases = vec![
            PricePhaseRow {
                phase_id: "sph_1".into(),
                subscription_id: "sub_test1".into(),
                phase_order: 0,
                phase_kind: "promo".into(),
                amount_text: "15.00".into(),
                currency: "CNY".into(),
                starts_on: Some("2026-11-01".into()),
                ends_on: None,
                cycle_count: Some(3),
                created_at: 1,
            },
            PricePhaseRow {
                phase_id: "sph_2".into(),
                subscription_id: "sub_test1".into(),
                phase_order: 1,
                phase_kind: "regular".into(),
                amount_text: "45.00".into(),
                currency: "CNY".into(),
                starts_on: None,
                ends_on: None,
                cycle_count: None,
                created_at: 1,
            },
        ];

        // Already-paid current period with auto_renew=false -> 0 future charges & no regular step-up projection
        let ev = evaluate_subscription(sub.clone(), &phases, &[], today);
        assert_eq!(ev.forward_12m_cents, 0);
        assert_eq!(ev.monthly_equiv_current_cents, 1500);
        assert_eq!(ev.monthly_equiv_regular_cents, 1500);
        let (_, stepups, _) = build_proactive_radar(&[ev], parse_iso_days("2027-01-25").unwrap());
        assert!(stepups.is_empty());

        // Single future scheduled charge (anchor > today) -> at most 1 cycle counted
        sub.anchor_date = Some("2026-12-05".into());
        let ev_future = evaluate_subscription(sub, &phases, &[], today);
        assert_eq!(ev_future.next_billing_date.as_deref(), Some("2026-12-05"));
        assert_eq!(ev_future.forward_12m_cents, 1500);
    }

    #[test]
    fn month_end_anchor_preserves_day_31_across_february_in_phases_and_cashflow() {
        let today = parse_iso_days("2026-02-15").unwrap();
        let sub = mk_sub("2026-01-31", "month", 1);
        let phases = vec![
            PricePhaseRow {
                phase_id: "sph_1".into(),
                subscription_id: "sub_test1".into(),
                phase_order: 0,
                phase_kind: "promo".into(),
                amount_text: "10.00".into(),
                currency: "CNY".into(),
                starts_on: Some("2026-01-31".into()),
                ends_on: None,
                cycle_count: Some(2), // Jan 31, Feb 28 -> ends 2026-03-31
                created_at: 1,
            },
            PricePhaseRow {
                phase_id: "sph_2".into(),
                subscription_id: "sub_test1".into(),
                phase_order: 1,
                phase_kind: "regular".into(),
                amount_text: "30.00".into(),
                currency: "CNY".into(),
                starts_on: None, // 2026-03-31
                ends_on: Some("2026-05-31".into()), // Mar 31, Apr 30 (2 cycles)
                cycle_count: None,
                created_at: 1,
            },
            PricePhaseRow {
                phase_id: "sph_3".into(),
                subscription_id: "sub_test1".into(),
                phase_order: 2,
                phase_kind: "regular".into(),
                amount_text: "30.00".into(),
                currency: "CNY".into(),
                starts_on: Some("2026-05-31".into()),
                ends_on: None,
                cycle_count: None,
                created_at: 1,
            },
        ];
        let ev = evaluate_subscription(sub, &phases, &[], today);
        assert_eq!(ev.next_billing_date.as_deref(), Some("2026-02-28"));
        // Promo phase ends 2026-03-31: only Feb 28 remains (Mar 31 does NOT drift to Mar 28!)
        assert_eq!(ev.phases[0].ends_on.as_deref(), Some("2026-03-31"));
        assert_eq!(ev.phases[0].remaining_cycles, Some(1));
        // Second phase starts 2026-03-31, ends 2026-05-31: skips Feb 28 (< starts_on), counts Mar 31 & Apr 30 = 2
        assert_eq!(ev.phases[1].remaining_cycles, Some(2));
        // Forward 12m: Feb 28 (10) + 11 regular cycles Mar 31..Jan 31 (11 * 30) = 340.00
        assert_eq!(ev.forward_12m_cents, 34000);
    }
}
