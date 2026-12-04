  // --- Asset grouping & First-Class Subscription Plans (1B) ---
  const RECURRING_MONTHLY = {
    monthly: 1,
    quarterly: 1 / 3,
    semi_annual: 1 / 6,
    yearly: 1 / 12,
    biennial: 1 / 24,
    weekly: 52 / 12,
  };
  const RECURRING_YEARLY = {
    monthly: 12,
    quarterly: 4,
    semi_annual: 2,
    yearly: 1,
    biennial: 0.5,
    weekly: 52,
  };

  function cycleSpecFromBillingCycle(cycle, unit, count) {
    const cnt = Math.max(1, Math.round(Number(count) || 1));
    if (cycle === "custom" && ["day", "week", "month", "year"].includes(unit)) {
      return { unit, count: cnt };
    }
    if (cycle === "weekly") return { unit: "week", count: 1 };
    if (cycle === "monthly") return { unit: "month", count: 1 };
    if (cycle === "quarterly") return { unit: "month", count: 3 };
    if (cycle === "semi_annual") return { unit: "month", count: 6 };
    if (cycle === "yearly") return { unit: "year", count: 1 };
    if (cycle === "biennial") return { unit: "year", count: 2 };
    if (["day", "week", "month", "year"].includes(unit)) return { unit, count: cnt };
    return null;
  }

  function cyclesPerMonthForSpec(spec) {
    if (!spec) return 0;
    const n = Math.max(1, spec.count || 1);
    if (spec.unit === "month") return 1 / n;
    if (spec.unit === "year") return 1 / (12 * n);
    if (spec.unit === "week") return (52 / 12) / n;
    if (spec.unit === "day") return (365 / 12) / n;
    return 0;
  }

  function cyclesPerYearForSpec(spec) {
    if (!spec) return 0;
    const n = Math.max(1, spec.count || 1);
    if (spec.unit === "month") return 12 / n;
    if (spec.unit === "year") return 1 / n;
    if (spec.unit === "week") return 52 / n;
    if (spec.unit === "day") return 365 / n;
    return 0;
  }

  function itemDate(it) {
    return it.annotation?.bill_date || it.period_fact?.value?.period_start || "";
  }

  function compareItemsNewestFirst(a, b) {
    const dCmp = itemDate(b).localeCompare(itemDate(a));
    if (dCmp !== 0) return dCmp;
    const tA = Number(a.latest_recorded_at || a.recorded_at || 0);
    const tB = Number(b.latest_recorded_at || b.recorded_at || 0);
    if (tB !== tA) return tB - tA;
    return String(b.source_id || "").localeCompare(String(a.source_id || ""));
  }

  function isoOf(d) {
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
  }

  function addDaysIso(iso, days) {
    if (!iso || !/^\d{4}-\d{2}-\d{2}$/.test(iso)) return "";
    const [y, m, d] = iso.split("-").map(Number);
    return isoOf(new Date(y, m - 1, d + days));
  }

  function shiftCadence(iso, unit, count, steps) {
    if (!iso || !/^\d{4}-\d{2}-\d{2}$/.test(iso)) return "";
    const [y, m, d] = iso.split("-").map(Number);
    const n = Math.max(1, Math.round(Number(count) || 1)) * steps;
    if (unit === "day") return isoOf(new Date(y, m - 1, d + n));
    if (unit === "week") return isoOf(new Date(y, m - 1, d + 7 * n));
    const months = unit === "year" ? 12 * n : n;
    const total = y * 12 + (m - 1) + months;
    const ny = Math.floor(total / 12);
    const nm = ((total % 12) + 12) % 12;
    const dim = new Date(ny, nm + 1, 0).getDate();
    return isoOf(new Date(ny, nm, Math.min(d, dim)));
  }

  function shiftDate(iso, cycle, n, unit, count) {
    const spec = cycleSpecFromBillingCycle(cycle, unit, count);
    if (!spec) return iso;
    return shiftCadence(iso, spec.unit, spec.count, n);
  }

  function activePhaseForDate(sub, isoDate) {
    const phases = Array.isArray(sub?.phases) ? sub.phases : [];
    if (!phases.length) {
      if (sub?.upcoming_amount_text && sub?.upcoming_currency) {
        return { phase_kind: "regular", amount_text: sub.upcoming_amount_text, amount_cents: sub.upcoming_amount_cents || amountToCents(sub.upcoming_amount_text), currency: sub.upcoming_currency };
      }
      return null;
    }
    const sorted = [...phases].sort((a, b) => (a.phase_order ?? 0) - (b.phase_order ?? 0));
    const anchor = sub.anchor_date || sorted[0].starts_on || localTodayStr();
    const spec = cycleSpecFromBillingCycle(sub.billing_cycle, sub.cadence_unit, sub.cadence_count) || { unit: "month", count: 1 };
    let cursor = anchor;
    for (let i = 0; i < sorted.length; i++) {
      const p = sorted[i];
      const pStart = p.starts_on || cursor;
      let pEnd = p.ends_on || "";
      if (!pEnd && Number(p.cycle_count) > 0 && pStart && /^\d{4}-\d{2}-\d{2}$/.test(pStart)) {
        // ends_on is exclusive boundary of the last cycle when stepping by cycle_count
        pEnd = addDaysIso(shiftCadence(pStart, spec.unit, spec.count, Number(p.cycle_count)), -1);
      }
      const nextPhase = sorted[i + 1];
      if (nextPhase?.starts_on && isoDate >= nextPhase.starts_on) {
        cursor = nextPhase.starts_on;
        continue;
      }
      if (pEnd && isoDate > pEnd && nextPhase) {
        cursor = addDaysIso(pEnd, 1);
        continue;
      }
      return { ...p, is_stepup: i > 0 && sorted[0].phase_kind !== "regular" };
    }
    const last = sorted[sorted.length - 1];
    return { ...last, is_stepup: sorted.length > 1 && sorted[0].phase_kind !== "regular" };
  }

  function estimatePhased12Months(spec, anchorDate, phases, shareRatio = 1) {
    if (!spec || !anchorDate || !/^\d{4}-\d{2}-\d{2}$/.test(anchorDate) || !phases.length) return null;
    const endHorizon = shiftCadence(anchorDate, "year", 1, 1);
    let totalCents = 0;
    let chargeCount = 0;
    let stepDate = "";
    const p0 = phases[0];
    const p1 = phases[1] || null;
    if (p0 && p1) {
      if (p1.starts_on) stepDate = p1.starts_on;
      else if (p0.ends_on) stepDate = addDaysIso(p0.ends_on, 1);
      else if (Number(p0.cycle_count) > 0) stepDate = shiftCadence(anchorDate, spec.unit, spec.count, Number(p0.cycle_count));
    }
    let d = anchorDate;
    for (let step = 0; step < 400 && d < endHorizon; step++) {
      let ph = p0;
      if (p1) {
        if (Number(p0.cycle_count) > 0 && !p0.ends_on && !p1.starts_on) {
          ph = step < Number(p0.cycle_count) ? p0 : p1;
        } else if (stepDate && d >= stepDate) {
          ph = p1;
        }
      }
      const c = amountToCents(ph?.amount_text);
      totalCents += Math.round(c * shareRatio);
      chargeCount += 1;
      d = shiftCadence(anchorDate, spec.unit, spec.count, step + 1);
    }
    return { totalCents, chargeCount, stepDate };
  }

  // 消费后端 1B 订阅计划字段，若为旧记录则以修复 Day-0 与月末偏移后的兜底逻辑计算
  function nextRenewalInfo(item, sub) {
    if (sub) {
      const st = sub.lifecycle_status || "active";
      if (st === "cancelled" || st === "paused") {
        return { inactive: true, status: st, cancelDate: sub.cancel_effective_date || null, fromPlan: true };
      }
      if (sub.next_billing_date && /^\d{4}-\d{2}-\d{2}$/.test(sub.next_billing_date)) {
        const daysLeft = typeof sub.days_until_next === "number"
          ? sub.days_until_next
          : localCalendarDaysDiff(sub.next_billing_date);
        return {
          stale: Boolean(sub.is_stale),
          date: sub.next_billing_date,
          daysLeft,
          pct: typeof sub.cycle_progress_pct === "number" ? sub.cycle_progress_pct : 50,
          fromPlan: true,
          autoRenew: sub.auto_renew !== false,
          status: st,
          cancelDate: sub.cancel_effective_date || null,
          last: sub.anchor_date || item?.period_fact?.value?.period_end || item?.annotation?.bill_date || "",
        };
      }
      if (st === "cancel_at_period_end" && sub.cancel_effective_date) {
        const daysLeft = localCalendarDaysDiff(sub.cancel_effective_date);
        return {
          stale: false,
          date: sub.cancel_effective_date,
          daysLeft,
          pct: daysLeft <= 0 ? 100 : 75,
          fromPlan: true,
          autoRenew: false,
          status: st,
          cancelDate: sub.cancel_effective_date,
        };
      }
    }
    const ann = item?.annotation || {};
    const cycle = ann.billing_cycle;
    const spec = cycleSpecFromBillingCycle(cycle);
    if (!spec) return null;
    const per = item.period_fact?.value;
    const today = localTodayStr();
    // 若发票写明了完整覆盖期（如 11-01 至 11-30），下期扣费日为 period_end + 1 天（12-01）
    const usingPeriodEnd = Boolean(per?.period_end && /^\d{4}-\d{2}-\d{2}$/.test(per.period_end));
    const anchor = usingPeriodEnd
      ? (per.period_start && per.period_end >= per.period_start ? addDaysIso(per.period_end, 1) : per.period_end)
      : (ann.bill_date || per?.period_start);
    if (!anchor || !/^\d{4}-\d{2}-\d{2}$/.test(anchor)) return null;
    let date = anchor;
    let steps = 0;
    // 修复 Day-0 bug：当无显式 period_end 且 bill_date == 今天时，自动推至下一周期
    if (!usingPeriodEnd) {
      while (date <= today && steps < 600) { steps += 1; date = shiftCadence(anchor, spec.unit, spec.count, steps); }
    } else {
      while (date < today && steps < 600) { steps += 1; date = shiftCadence(anchor, spec.unit, spec.count, steps); }
    }
    if (steps > 2 && usingPeriodEnd) return { stale: true, last: per.period_end };
    const prev = shiftCadence(date, spec.unit, spec.count, -1);
    const daysLeft = localCalendarDaysDiff(date);
    const span = Math.max(1, localCalendarDaysDiff(date) - localCalendarDaysDiff(prev));
    const pct = Math.max(0, Math.min(100, Math.round(((span - daysLeft) / span) * 100)));
    return { stale: false, date, daysLeft, pct, autoRenew: true, status: "active" };
  }

  function subscriptionIdentityKey(it) {
    const ann = it.annotation || {};
    const amt = it.amount_fact?.value;
    return [
      "subscription",
      (ann.vendor || it.display_name || "").trim().toLowerCase(),
      (ann.plan_name || "").trim().toLowerCase(),
      (ann.account_label || "").trim().toLowerCase(),
      ann.billing_cycle || "",
      amt?.currency || "",
    ].join("|");
  }

  function subscriptionOfItem(itemOrId) {
    const sid = typeof itemOrId === "string" ? itemOrId : itemOrId?.source_id;
    const subId = typeof itemOrId === "object" ? itemOrId?.subscription_id : null;
    if (subId && state.subscriptionsById.has(subId)) return state.subscriptionsById.get(subId);
    if (sid && state.subscriptionBySourceId.has(sid)) return state.subscriptionBySourceId.get(sid);
    return null;
  }

  function buildAssetGroups(ws) {
    const itemsById = new Map();
    for (const it of ws.items || []) itemsById.set(it.source_id, it);

    const groups = [];
    const consumedSourceIds = new Set();

    // 1. 优先用后端一等订阅计划 `ws.subscriptions` 构建分组
    for (const sub of ws.subscriptions || []) {
      const linked = [];
      for (const sid of sub.linked_source_ids || []) {
        const it = itemsById.get(sid);
        if (it && !it.status_flags?.is_csv_statement) {
          linked.push(it);
          consumedSourceIds.add(sid);
        }
      }
      if (sub.latest_source_id && !consumedSourceIds.has(sub.latest_source_id)) {
        const it = itemsById.get(sub.latest_source_id);
        if (it && !it.status_flags?.is_csv_statement) {
          linked.push(it);
          consumedSourceIds.add(sub.latest_source_id);
        }
      }
      linked.sort(compareItemsNewestFirst);
      const latest = (sub.latest_source_id && itemsById.get(sub.latest_source_id)) || linked[0] || null;
      if (!latest) continue; // 无关联 source 的纯计划留待视图按需处理
      const curPhaseAmt = sub.current_phase?.amount_text;
      const hasCurPhaseAmt = curPhaseAmt != null && String(curPhaseAmt).trim() !== "";
      const cur = (hasCurPhaseAmt ? sub.current_phase?.currency : null) || sub.upcoming_currency || latest.amount_fact?.value?.currency || "CNY";
      const amtText = hasCurPhaseAmt
        ? String(curPhaseAmt)
        : (sub.upcoming_amount_text || latest.amount_fact?.value?.amount_text || "");
      const isInactive = sub.lifecycle_status === "cancelled" || sub.lifecycle_status === "paused";
      const monthlyCents = typeof sub.monthly_equiv_current_cents === "number" ? sub.monthly_equiv_current_cents : 0;
      const monthlyRegularCents = typeof sub.monthly_equiv_regular_cents === "number" ? sub.monthly_equiv_regular_cents : monthlyCents;
      const forward12mCents = typeof sub.forward_12m_cents === "number" ? sub.forward_12m_cents : monthlyCents * 12;

      groups.push({
        key: `sub|${sub.subscription_id}`,
        subscriptionId: sub.subscription_id,
        sub,
        kind: "subscription",
        items: linked.length ? linked : [latest],
        latest,
        cycle: sub.billing_cycle || latest.annotation?.billing_cycle || "monthly",
        amount: amtText ? { currency: cur, amount_text: amtText } : (latest.amount_fact?.value || null),
        currency: cur,
        cents: amtText ? amountToCents(amtText) : 0,
        renewal: nextRenewalInfo(latest, sub),
        monthlyCents: isInactive ? 0 : monthlyCents,
        monthlyRegularCents: isInactive ? 0 : monthlyRegularCents,
        yearlyCents: isInactive ? 0 : forward12mCents,
        forward12mCents: isInactive ? 0 : forward12mCents,
        isActive: !isInactive,
      });
    }

    // 2. 其余非订阅资产或旧库未关联订阅的兜底分组
    const map = new Map();
    for (const it of ws.items || []) {
      if (it.status_flags?.is_csv_statement) continue;
      if (consumedSourceIds.has(it.source_id)) continue;
      const ann = it.annotation || {};
      const kind = ann.asset_kind || "general";
      const key = kind === "subscription"
        ? subscriptionIdentityKey(it)
        : `${kind}|${it.source_id}`;
      if (!map.has(key)) map.set(key, { key, kind, items: [] });
      map.get(key).items.push(it);
    }

    for (const g of map.values()) {
      g.items.sort(compareItemsNewestFirst);
      const latest = g.items[0];
      g.latest = latest;
      g.sub = null;
      g.cycle = latest.annotation?.billing_cycle || "unknown";
      g.amount = latest.amount_fact?.value || null;
      g.currency = g.amount?.currency || "CNY";
      g.cents = g.amount ? amountToCents(g.amount.amount_text) : 0;
      g.renewal = g.kind === "subscription" ? nextRenewalInfo(latest, null) : null;
      const spec = cycleSpecFromBillingCycle(g.cycle);
      const mCents = g.kind === "subscription" && g.amount && spec ? Math.round(g.cents * cyclesPerMonthForSpec(spec)) : 0;
      const yCents = g.kind === "subscription" && g.amount && spec ? Math.round(g.cents * cyclesPerYearForSpec(spec)) : 0;
      g.monthlyCents = mCents;
      g.monthlyRegularCents = mCents;
      g.yearlyCents = yCents;
      g.forward12mCents = yCents;
      g.isActive = g.kind === "subscription";
      groups.push(g);
    }

    return groups;
  }

  function groupOfItem(sourceId) {
    return (state.groups || []).find((g) => g.items.some((i) => i.source_id === sourceId)) || null;
  }

  // 每月/未来12月折算：分币种明细 + 归一主币种汇总
  function recurringTotals(groups) {
    const out = {};
    (groups || []).forEach((g) => {
      if (g.kind !== "subscription" || !g.isActive) return;
      if (!g.monthlyCents && !g.monthlyRegularCents && !g.forward12mCents) return;
      const cur = g.currency || g.amount?.currency;
      if (!cur) return;
      if (!out[cur]) out[cur] = { monthly: 0, regularMonthly: 0, yearly: 0 };
      out[cur].monthly += g.monthlyCents || 0;
      out[cur].regularMonthly += g.monthlyRegularCents || g.monthlyCents || 0;
      out[cur].yearly += g.forward12mCents || g.yearlyCents || 0;
    });
    return Object.entries(out)
      .map(([cur, v]) => [cur, v.monthly, v.yearly, v.regularMonthly])
      .sort((a, b) => b[1] - a[1]);
  }

  function normalizedRecurringSummary(groups, baseCur) {
    const totals = recurringTotals(groups);
    const normM = sumNormalizedEntries(totals.map(([c, m]) => [c, m]), baseCur);
    const normRegM = sumNormalizedEntries(totals.map(([c, , , rm]) => [c, rm]), baseCur);
    const normY = sumNormalizedEntries(totals.map(([c, , y]) => [c, y]), baseCur);
    const skippedCurs = [...new Set([...normM.skippedCurs, ...normRegM.skippedCurs, ...normY.skippedCurs])];
    return {
      totals,
      currentMonthlyCents: normM.totalCents,
      regularMonthlyCents: normRegM.totalCents,
      forward12mCents: normY.totalCents,
      hasForeign: normM.foreignConverted || normRegM.foreignConverted || normY.foreignConverted,
      skippedCurs,
    };
  }

  function reimbStatusOf(it) {
    const ann = it.annotation || {};
    if (ann.reimburse_status && ann.reimburse_status !== "none") return ann.reimburse_status;
    return ann.asset_kind === "reimbursable" ? "pending" : null;
  }

  function relDayLabel(days) {
    if (days === 0) return "今天";
    if (days === 1) return "明天";
    if (days < 0) return `${-days} 天前`;
    return `${days} 天后`;
  }

  function moneyListText(byCur) {
    return Object.entries(byCur).filter(([, c]) => c > 0).map(([cur, c]) => formatMoneyShort(cur, centsToText(c))).join(" + ");
  }

  // --- Reimbursements: three-column kanban with drag & drop ---
  const KANBAN_COLS = [
    { status: "pending", label: "待报销", pill: "amber" },
    { status: "submitted", label: "已提交", pill: "blue" },
    { status: "reimbursed", label: "已到账", pill: "green" },
  ];

  function renderReimburseKanban(list, stage) {
    const items = list.filter((it) => reimbStatusOf(it));
    const targetCur = effectiveFxTarget(state.workspace);
    const ticket = (it) => {
      const ann = it.annotation || {};
      const a = it.amount_fact?.value;
      const st = reimbStatusOf(it);
      const brand = brandStyleFor(ann.vendor || it.display_name);
      const nextSt = REIMBURSE_META[st].next;
      const equiv = a?.amount_text ? formatNormalizedEquiv(a.currency, a.amount_text, targetCur) : "";
      return `
        <article class="ticket" tabindex="0" role="button" draggable="true" data-ticket-sid="${esc(it.source_id)}" data-source-id="${esc(it.source_id)}">
          <div class="tk-top">
            <span class="brand-badge brand-badge-sm" style="background:${brand.bg}">${esc(brand.mark)}</span>
            <span class="tk-name"><strong>${esc(ann.vendor || it.display_name)}</strong><small>${esc(ann.plan_name || ann.category || "")}</small></span>
          </div>
          <div class="tk-amt sensitive num">${a?.amount_text ? renderEditorialMoney(a.currency, a.amount_text, !CURRENCY_SYMBOLS[a.currency]) : "缺少金额"}${equiv ? `<span class="tk-equiv">${esc(equiv)}</span>` : ""}</div>
          <div class="tk-meta">${esc([ann.bill_date, ann.notes].filter(Boolean).join(" · ").slice(0, 48))}</div>
          <div class="tk-perf"></div>
          <div class="tk-foot">
            <span class="sensitive">${esc(ann.account_label || "未分组")}</span>
            ${st !== "reimbursed" ? `<button type="button" class="tk-next" data-reimb-sid="${esc(it.source_id)}" data-reimb-cur="${esc(st)}">${esc(REIMBURSE_META[nextSt].label)} ${ICO.arrowRight}</button>` : `<span class="tk-done">${ICO.check} 已到账</span>`}
          </div>
        </article>`;
    };
    const colsHtml = KANBAN_COLS.map((col) => {
      const colItems = items.filter((it) => reimbStatusOf(it) === col.status);
      const sum = {};
      colItems.forEach((it) => { const a = it.amount_fact?.value; if (a?.amount_text) sum[a.currency] = (sum[a.currency] || 0) + amountToCents(a.amount_text); });
      const entries = Object.entries(sum).filter(([, c]) => c > 0);
      const norm = sumNormalizedEntries(entries, targetCur);
      const sumDisp = norm.convertedCount > 0
        ? `${norm.foreignConverted ? "≈ " : ""}${formatMoneyShort(targetCur, centsToText(norm.totalCents))}`
        : moneyListText(sum);
      const rawTip = norm.foreignConverted ? `原币种：${moneyListText(sum)}` : "";
      return `
        <section class="kb-col" data-kb-status="${col.status}">
          <header class="kb-head">
            <span class="micro-pill ${col.pill}">${col.label}</span>
            <span class="kb-sum sensitive" ${rawTip ? `title="${esc(rawTip)}"` : ""}>${esc(sumDisp)}</span>
            <span class="kb-n">${colItems.length}</span>
          </header>
          <div class="kb-list">${colItems.map(ticket).join("") || `<div class="kb-empty">拖到这里</div>`}</div>
        </section>`;
    }).join("");
    stage.innerHTML = `<div class="kb-board">${colsHtml}</div>`;
    bindStageActions(stage);

    stage.querySelectorAll(".ticket").forEach((t) => {
      t.addEventListener("dragstart", (e) => {
        state.internalDrag = true;
        e.dataTransfer.effectAllowed = "move";
        e.dataTransfer.setData("text/plain", t.getAttribute("data-ticket-sid"));
        requestAnimationFrame(() => t.classList.add("dragging"));
      });
      t.addEventListener("dragend", () => {
        state.internalDrag = false;
        t.classList.remove("dragging");
        stage.querySelectorAll(".kb-col").forEach((c) => c.classList.remove("drop-hot"));
      });
    });
    stage.querySelectorAll(".kb-col").forEach((col) => {
      col.addEventListener("dragover", (e) => { if (!state.internalDrag) return; e.preventDefault(); col.classList.add("drop-hot"); });
      col.addEventListener("dragleave", (e) => { if (!col.contains(e.relatedTarget)) col.classList.remove("drop-hot"); });
      col.addEventListener("drop", (e) => {
        if (!state.internalDrag) return;
        e.preventDefault();
        e.stopPropagation();
        col.classList.remove("drop-hot");
        const sid = e.dataTransfer.getData("text/plain");
        const target = col.getAttribute("data-kb-status");
        const it = (state.workspace?.items || []).find((i) => i.source_id === sid);
        if (it && reimbStatusOf(it) !== target) setReimburseStatus(sid, target);
      });
    });
  }

  function renewalSortScore(it) {
    const ann = it.annotation || {};
    const kind = ann.asset_kind || "general";
    if (kind === "subscription") {
      const g = groupOfItem(it.source_id);
      const sub = g?.sub || subscriptionOfItem(it);
      if (sub && (sub.lifecycle_status === "cancelled" || sub.lifecycle_status === "paused")) return 999990;
      const r = g?.renewal || nextRenewalInfo(it, sub);
      if (r && !r.inactive && !r.stale && typeof r.daysLeft === "number") return r.daysLeft;
      if (sub?.phase_transition_date) {
        const d = localCalendarDaysDiff(sub.phase_transition_date);
        if (d !== null) return d;
      }
      return 999900;
    }
    if (kind === "hardware" && ann.warranty_end) {
      const w = localCalendarDaysDiff(ann.warranty_end);
      if (w !== null && w >= 0) return w + 5000;
    }
    return 999950;
  }

  function filteredItems(ws) {
    const q = state.searchQuery.trim().toLowerCase();
    const list = (ws.items || []).filter((item) => {
      const ann = item.annotation || {};
      const amtVal = item.amount_fact ? item.amount_fact.value : null;
      const flags = item.status_flags || {};
      const kind = ann.asset_kind || "general";

      if (state.collection === "subscription" && kind !== "subscription") return false;
      if (state.collection === "license" && kind !== "license") return false;
      if (state.collection === "hardware" && kind !== "hardware") return false;
      if (state.collection === "reimbursable") {
        if (kind !== "reimbursable" && (!ann.reimburse_status || ann.reimburse_status === "none")) return false;
      }
      if (state.collection === "csv" && !flags.is_csv_statement) return false;

      if (state.accountFilter === UNGROUPED_ACCOUNT) {
        if ((ann.account_label || "").trim() !== "") return false;
      } else if (state.accountFilter && (ann.account_label || "") !== state.accountFilter) {
        return false;
      }
      if (state.currencyFilter && (!amtVal || amtVal.currency !== state.currencyFilter)) return false;
      if (state.categoryFilter && (ann.category || "未分类") !== state.categoryFilter) return false;

      if (q) {
        const sub = subscriptionOfItem(item);
        const hay = [
          ann.vendor, ann.plan_name, ann.account_label, ann.category,
          ann.notes, ann.license_scope, ann.warranty_end, item.display_name,
          item.mail_account_label, sub?.vendor, sub?.plan_name, sub?.notes,
          amtVal ? `${amtVal.currency} ${amtVal.amount_text}` : "",
        ].filter(Boolean).join(" ").toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });

    if (state.sortOrder === "renewal_asc") {
      list.sort((a, b) => renewalSortScore(a) - renewalSortScore(b));
    } else if (state.sortOrder === "amount_desc") {
      const targetCur = effectiveBaseCurrency(ws);
      const sortVal = (it) => {
        const v = it.amount_fact?.value;
        if (!v?.amount_text) return -1;
        const c = amountToCents(v.amount_text);
        const nc = convertCents(c, v.currency, targetCur);
        return nc !== null ? nc : c;
      };
      list.sort((a, b) => sortVal(b) - sortVal(a));
    } else if (state.sortOrder === "date_desc") {
      list.sort(compareItemsNewestFirst);
    }
    return list;
  }

