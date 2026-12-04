  // --- View B: 70/30 Split Timeline Calendar + Month Agenda (1B Phased + 2A Normalized) ---
  function renderCalendarPane(ws) {
    const pane = $("pane-calendar");
    const year = state.calendarYear;
    const month = state.calendarMonth;
    const baseCur = effectiveBaseCurrency(ws);
    if (state.activeNav === "calendar") markScene(`calendar|${year}-${month}|${baseCur}`);
    const startWeekday = new Date(year, month, 1).getDay();
    const daysInMonth = new Date(year, month + 1, 0).getDate();
    const prevMonthDays = new Date(year, month, 0).getDate();
    const today = new Date();
    const monthStartIso = `${year}-${String(month + 1).padStart(2, "0")}-01`;
    const monthEndIso = `${year}-${String(month + 1).padStart(2, "0")}-${String(daysInMonth).padStart(2, "0")}`;

    const eventsByDay = {};
    const agenda = [];
    const addEvt = (day, evt) => {
      if (!eventsByDay[day]) eventsByDay[day] = [];
      eventsByDay[day].push(evt);
      agenda.push({ day, ...evt });
    };

    // 记录每个订阅本月是否已有真实已录账单（避免同日/同月重复推算）
    const realSubMonthMap = new Map(); // subKeyOrId -> Set<day>
    const linkedSourceIds = new Set();
    for (const sub of ws.subscriptions || []) {
      for (const sid of sub.linked_source_ids || []) linkedSourceIds.add(sid);
      if (sub.latest_source_id) linkedSourceIds.add(sub.latest_source_id);
    }

    // 1. 先绘制所有历史已录真实账单与硬件保修截止日
    for (const item of ws.items || []) {
      const ann = item.annotation || {};
      const amtVal = item.amount_fact?.value;
      const perVal = item.period_fact?.value;
      const sub = subscriptionOfItem(item);
      const title = sub?.vendor || ann.vendor || item.display_name;

      if (ann.warranty_end && /^\d{4}-\d{2}-\d{2}$/.test(ann.warranty_end)) {
        const [wy, wm, wd] = ann.warranty_end.split("-").map(Number);
        if (wy === year && wm === month + 1) {
          addEvt(wd, { kind: "warranty", source_id: item.source_id, title, money: "保修截止", sub: "硬件保修日" });
        }
      }
      if (!amtVal?.amount_text) continue;
      const money = formatMoneyShort(amtVal.currency, amtVal.amount_text);
      const cents = amountToCents(amtVal.amount_text);
      const realDateStr = ann.bill_date || perVal?.period_start;
      if (realDateStr && /^\d{4}-\d{2}-\d{2}$/.test(realDateStr)) {
        const [ry, rm, rd] = realDateStr.split("-").map(Number);
        if (ry === year && rm === month + 1) {
          addEvt(rd, {
            kind: "real",
            source_id: item.source_id,
            title,
            money,
            currency: amtVal.currency,
            cents,
            sub: (sub?.account_label || ann.account_label) ? `账单日 · ${sub?.account_label || ann.account_label}` : "账单日",
          });
          const key = sub ? `sub|${sub.subscription_id}` : subscriptionIdentityKey(item);
          if (!realSubMonthMap.has(key)) realSubMonthMap.set(key, new Set());
          realSubMonthMap.get(key).add(rd);
        }
      }
    }

    // 2. 用一等订阅计划 `ws.subscriptions` 按阶段推算未来/当月扣费（支持优惠→原价切换、到期不续与取消生效日）
    for (const sub of ws.subscriptions || []) {
      const st = sub.lifecycle_status || "active";
      if (st === "cancelled" || st === "paused") continue;
      const sid = sub.latest_source_id || sub.linked_source_ids?.[0] || "";
      const key = `sub|${sub.subscription_id}`;
      const realDays = realSubMonthMap.get(key) || new Set();
      const spec = cycleSpecFromBillingCycle(sub.billing_cycle, sub.cadence_unit, sub.cadence_count);
      if (!spec) continue;

      // 若已取消续费且取消生效日在本月，标注“可用至今日”
      if (st === "cancel_at_period_end" && sub.cancel_effective_date && sub.cancel_effective_date >= monthStartIso && sub.cancel_effective_date <= monthEndIso) {
        const cd = Number(sub.cancel_effective_date.slice(8, 10));
        addEvt(cd, {
          kind: "warranty",
          source_id: sid,
          title: sub.vendor || "订阅",
          money: "到期停续",
          sub: "已取消自动续费 · 服务可用至本日",
        });
        continue;
      }

      const startAnchor = sub.next_billing_date || sub.anchor_date;
      if (!startAnchor || !/^\d{4}-\d{2}-\d{2}$/.test(startAnchor)) continue;

      // 到期不续仅推算单次 upcoming（不再无限循环）
      if (sub.auto_renew === false || st === "cancel_at_period_end") {
        if (startAnchor >= monthStartIso && startAnchor <= monthEndIso) {
          const dDay = Number(startAnchor.slice(8, 10));
          if (!realDays.has(dDay)) {
            const ph = activePhaseForDate(sub, startAnchor);
            const cur = ph?.currency || sub.upcoming_currency || "CNY";
            const amtText = ph?.amount_text || sub.upcoming_amount_text || "";
            if (amtText) {
              addEvt(dDay, {
                kind: "projected",
                source_id: sid,
                title: sub.vendor || "订阅",
                money: formatMoneyShort(cur, amtText),
                currency: cur,
                cents: amountToCents(amtText),
                sub: `${st === "cancel_at_period_end" ? "到期前末期" : "到期不续"}${sub.account_label ? ` · ${sub.account_label}` : ""}`,
              });
            }
          }
        }
        continue;
      }

      // 周期自动续费：优先基于原始 anchor_date 步进（避免 1/31→2/28→3/28 月末漂移），再过滤 >= startAnchor 落在本月的预计扣费日
      const hasValidSeriesAnchor = !sub.next_billing_date_override
        && sub.anchor_date
        && /^\d{4}-\d{2}-\d{2}$/.test(sub.anchor_date)
        && sub.anchor_date <= startAnchor;
      let seriesAnchor = hasValidSeriesAnchor ? sub.anchor_date : startAnchor;
      let cursor = seriesAnchor;
      let step = 0;
      const maxSteps = spec.unit === "day" ? 900 : 240;
      // 若 startAnchor 晚于本月，直接跳过
      if (startAnchor > monthEndIso) continue;
      const floorIso = startAnchor > monthStartIso ? startAnchor : monthStartIso;
      while (cursor < floorIso && step < maxSteps) {
        step += 1;
        cursor = shiftCadence(seriesAnchor, spec.unit, spec.count, step);
      }
      if (cursor < floorIso && seriesAnchor !== startAnchor) {
        seriesAnchor = startAnchor;
        cursor = startAnchor;
        step = 0;
        while (cursor < floorIso && step < maxSteps) {
          step += 1;
          cursor = shiftCadence(seriesAnchor, spec.unit, spec.count, step);
        }
      }
      while (cursor >= monthStartIso && cursor <= monthEndIso && step < maxSteps) {
        if (sub.cancel_effective_date && cursor > sub.cancel_effective_date) break;
        const dDay = Number(cursor.slice(8, 10));
        // 若本月已有该订阅真实账单，仅当周付/日付多期且不同日才补后续推算
        const skipDuplicate = realDays.size > 0 && (spec.unit === "month" || spec.unit === "year" || realDays.has(dDay));
        if (!skipDuplicate) {
          const ph = activePhaseForDate(sub, cursor);
          const cur = ph?.currency || sub.upcoming_currency || "CNY";
          const amtText = ph?.amount_text || sub.upcoming_amount_text || "";
          if (amtText) {
            const isStepUp = Boolean(
              ph?.is_stepup
              && sub.phase_transition_date
              && cursor >= sub.phase_transition_date
              && sub.phase_transition_date >= monthStartIso
              && sub.phase_transition_date <= monthEndIso
            );
            const isPostStepRegular = Boolean(ph?.is_stepup);
            const phaseHint = isStepUp
              ? (sub.current_phase?.phase_kind === "trial" ? "试用转正" : "恢复原价")
              : isPostStepRegular
                ? "原价续费"
                : ph?.phase_kind === "promo"
                  ? "优惠期续费"
                  : ph?.phase_kind === "trial"
                    ? "试用期"
                    : "预计扣费";
            addEvt(dDay, {
              kind: isStepUp ? "stepup" : "projected",
              tag: isStepUp ? (sub.current_phase?.phase_kind === "trial" ? "转正" : "恢复原价") : "",
              shortTag: isStepUp ? "↑" : "",
              source_id: sid,
              title: sub.vendor || "订阅",
              money: formatMoneyShort(cur, amtText),
              currency: cur,
              cents: amountToCents(amtText),
              sub: `${phaseHint}${sub.account_label ? ` · ${sub.account_label}` : ""}`,
            });
          }
        }
        step += 1;
        cursor = shiftCadence(seriesAnchor, spec.unit, spec.count, step);
      }
    }

    // 3. 兜底：若存在尚未关联 `ws.subscriptions` 的旧订阅记录，按修复后的月末+1与同日稳定排序推算
    const legacyLatest = new Map();
    for (const item of ws.items || []) {
      if (linkedSourceIds.has(item.source_id)) continue;
      const ann = item.annotation || {};
      const amtVal = item.amount_fact?.value;
      if (ann.asset_kind !== "subscription" || !amtVal?.amount_text || !cycleSpecFromBillingCycle(ann.billing_cycle)) continue;
      const key = subscriptionIdentityKey(item);
      const prev = legacyLatest.get(key);
      if (!prev || compareItemsNewestFirst(item, prev) < 0) legacyLatest.set(key, item);
    }
    for (const [subKey, item] of legacyLatest.entries()) {
      const ann = item.annotation || {};
      const amtVal = item.amount_fact?.value;
      const perVal = item.period_fact?.value;
      const spec = cycleSpecFromBillingCycle(ann.billing_cycle);
      if (!spec || !amtVal?.amount_text) continue;
      const realDays = realSubMonthMap.get(subKey) || new Set();
      const hasPeriodEnd = Boolean(perVal?.period_end && /^\d{4}-\d{2}-\d{2}$/.test(perVal.period_end));
      const baseAnchor = hasPeriodEnd
        ? (perVal.period_start && perVal.period_end >= perVal.period_start ? addDaysIso(perVal.period_end, 1) : perVal.period_end)
        : (ann.bill_date || perVal?.period_start);
      if (!baseAnchor || !/^\d{4}-\d{2}-\d{2}$/.test(baseAnchor)) continue;
      let cursor = hasPeriodEnd ? baseAnchor : shiftCadence(baseAnchor, spec.unit, spec.count, 1);
      if (cursor > monthEndIso) continue;
      let step = hasPeriodEnd ? 0 : 1;
      while (cursor < monthStartIso && step < 240) {
        step += 1;
        cursor = shiftCadence(baseAnchor, spec.unit, spec.count, step);
      }
      while (cursor >= monthStartIso && cursor <= monthEndIso && step < 240) {
        const dDay = Number(cursor.slice(8, 10));
        const skipDup = realDays.size > 0 && (spec.unit === "month" || spec.unit === "year" || realDays.has(dDay));
        if (!skipDup) {
          addEvt(dDay, {
            kind: "projected",
            source_id: item.source_id,
            title: ann.vendor || item.display_name,
            money: formatMoneyShort(amtVal.currency, amtVal.amount_text),
            currency: amtVal.currency,
            cents: amountToCents(amtVal.amount_text),
            sub: ann.account_label ? `按周期推算 · ${ann.account_label}` : "按周期推算",
          });
        }
        step += 1;
        cursor = shiftCadence(baseAnchor, spec.unit, spec.count, step);
      }
    }

    agenda.sort((a, b) => a.day - b.day);
    const realTotals = {};
    const projTotals = {};
    for (const ev of agenda) {
      if (!ev.currency || !ev.cents) continue;
      if (ev.kind === "real") realTotals[ev.currency] = (realTotals[ev.currency] || 0) + ev.cents;
      else if (ev.kind === "projected" || ev.kind === "stepup") projTotals[ev.currency] = (projTotals[ev.currency] || 0) + ev.cents;
    }
    const realEntries = Object.entries(realTotals).filter(([, c]) => c > 0);
    const projEntries = Object.entries(projTotals).filter(([, c]) => c > 0);
    const normReal = sumNormalizedEntries(realEntries, baseCur);
    const normProj = sumNormalizedEntries(projEntries, baseCur);

    const monthFootHtml = (realEntries.length || projEntries.length)
      ? `
        <div class="agenda-total-foot">
          ${realEntries.length ? `
            <div class="agenda-total-row">
              <span>${month + 1} 月已录账单（${esc(baseCur)}）</span>
              <strong class="sensitive">${normReal.foreignConverted ? "≈ " : ""}${esc(formatMoneyShort(baseCur, centsToText(normReal.totalCents)))}</strong>
            </div>
            ${normReal.foreignConverted ? `<div style="font-size:11px;color:var(--ink-3);text-align:right" class="sensitive">原币种：${esc(realEntries.map(([c, v]) => formatMoneyShort(c, centsToText(v))).join(" + "))}</div>` : ""}
          ` : ""}
          ${projEntries.length ? `
            <div class="agenda-total-row" style="margin-top:${realEntries.length ? "6px" : "0"}">
              <span>${month + 1} 月预计扣费（${esc(baseCur)}）</span>
              <strong class="sensitive">${normProj.foreignConverted ? "≈ " : ""}${esc(formatMoneyShort(baseCur, centsToText(normProj.totalCents)))}</strong>
            </div>
            ${normProj.foreignConverted ? `<div style="font-size:11px;color:var(--ink-3);text-align:right" class="sensitive">原币种：${esc(projEntries.map(([c, v]) => formatMoneyShort(c, centsToText(v))).join(" + "))}</div>` : ""}
          ` : ""}
        </div>
      `
      : "";

    let cells = ["周日", "周一", "周二", "周三", "周四", "周五", "周六"].map((w) => `<div class="cal-wk">${w}</div>`).join("");
    for (let i = startWeekday - 1; i >= 0; i--) cells += `<div class="cal-cell other"><div class="cal-day">${prevMonthDays - i}</div></div>`;
    for (let d = 1; d <= daysInMonth; d++) {
      const isToday = today.getFullYear() === year && today.getMonth() === month && today.getDate() === d;
      const evts = eventsByDay[d] || [];
      const dayIso = `${year}-${String(month + 1).padStart(2, "0")}-${String(d).padStart(2, "0")}`;
      cells += `
        <div class="cal-cell ${isToday ? "today" : ""}">
          <div class="cal-day-row">
            <span class="cal-day">${d}${isToday ? " · 今天" : ""}</span>
            <button type="button" class="cal-add-btn" data-cal-add-date="${dayIso}" title="在 ${dayIso} 记一笔">+</button>
          </div>
          ${evts.map((ev) => `<button type="button" class="cal-evt ${ev.kind}" data-cal-sid="${esc(ev.source_id)}" title="${esc(ev.title)}${ev.tag ? ` · ${esc(ev.tag)}` : ""} ${esc(ev.money)}"><span class="cal-evt-name">${esc(ev.title)}</span>${ev.shortTag ? `<span class="cal-evt-tag" aria-label="${esc(ev.tag || "涨价")}">${esc(ev.shortTag)}</span>` : ""}<span class="${ev.kind === "warranty" ? "" : "sensitive num"}">${esc(ev.money)}</span></button>`).join("")}
        </div>
      `;
    }
    const trailing = (7 - ((startWeekday + daysInMonth) % 7)) % 7;
    for (let nd = 1; nd <= trailing; nd++) cells += `<div class="cal-cell other"><div class="cal-day">${nd}</div></div>`;

    const agendaHtml = agenda.length === 0
      ? `<p class="folio-p">本月没有账单、预计扣费或保修到期。</p>`
      : `<div class="agenda-list">${agenda.map((ev) => `
          <div class="agenda-row" tabindex="0" role="button" data-cal-sid="${esc(ev.source_id)}">
            <div style="display:flex;align-items:center;gap:10px;min-width:0">
              <div class="agenda-date-pill">${ev.day}</div>
              <div style="min-width:0">
                <div style="font-weight:700;font-size:13px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap">${esc(ev.title)}${ev.tag ? ` <span class="micro-pill rose" style="margin-left:4px">${esc(ev.tag)}</span>` : ""}</div>
                <div style="font-size:11.5px;color:var(--ink-3)">${esc(ev.sub)}</div>
              </div>
            </div>
            <span class="micro-pill ${ev.kind === "warranty" ? "iris" : ev.kind === "stepup" ? "rose" : ev.kind === "projected" ? "amber" : "slate"} ${ev.kind === "warranty" ? "" : "sensitive num"}">${esc(ev.money)}</span>
          </div>
        `).join("")}</div>`;

    pane.innerHTML = `
      <div class="cal-layout">
        <div class="cal-sheet">
          <div class="cal-header">
            <div class="cal-nav">
              <button type="button" id="cal-prev" class="btn btn-soft btn-sm">上月</button>
              <h3 class="cal-month-title">${year} 年 ${month + 1} 月</h3>
              <button type="button" id="cal-next" class="btn btn-soft btn-sm">下月</button>
              <button type="button" id="cal-today" class="btn btn-ghost btn-sm">本月</button>
            </div>
            <div class="cal-legend">
              <span><i class="ldot real"></i>账单日</span>
              <span><i class="ldot proj"></i>预计扣费</span>
              <span><i class="ldot war"></i>保修 / 停续</span>
            </div>
          </div>
          <div class="cal-grid">${cells}</div>
        </div>

        <aside class="agenda-card">
          <div>
            <h3 class="folio-h3">${month + 1} 月日程（${agenda.length} 项）</h3>
          </div>
          ${agendaHtml}
          ${monthFootHtml}
        </aside>
      </div>
    `;

    assignStagger(pane);
    if (state.calDir) {
      pane.querySelector(".cal-grid")?.classList.add(state.calDir > 0 ? "slide-from-right" : "slide-from-left");
      pane.querySelector(".cal-month-title")?.classList.add("flip");
      state.calDir = 0;
    }

    $("cal-prev").addEventListener("click", () => {
      state.calendarMonth -= 1;
      state.calDir = -1;
      if (state.calendarMonth < 0) { state.calendarMonth = 11; state.calendarYear -= 1; }
      renderCalendarPane(ws);
    });
    $("cal-next").addEventListener("click", () => {
      state.calendarMonth += 1;
      state.calDir = 1;
      if (state.calendarMonth > 11) { state.calendarMonth = 0; state.calendarYear += 1; }
      renderCalendarPane(ws);
    });
    $("cal-today").addEventListener("click", () => {
      const n = new Date();
      const diff = (n.getFullYear() * 12 + n.getMonth()) - (state.calendarYear * 12 + state.calendarMonth);
      state.calDir = Math.sign(diff);
      state.calendarYear = n.getFullYear();
      state.calendarMonth = n.getMonth();
      renderCalendarPane(ws);
    });
    pane.querySelectorAll("[data-cal-sid]").forEach((el) => {
      const openCalItem = () => {
        const sid = el.getAttribute("data-cal-sid");
        if (!sid) return;
        const found = (ws.items || []).find((i) => i.source_id === sid);
        if (found) openDrawer(found);
      };
      el.addEventListener("click", openCalItem);
      el.addEventListener("keydown", (e) => {
        if ((e.key === "Enter" || e.key === " ") && e.target === el) {
          e.preventDefault();
          openCalItem();
        }
      });
    });
    pane.querySelectorAll("[data-cal-add-date]").forEach((btn) => {
      btn.addEventListener("click", (e) => {
        e.stopPropagation();
        openManualModal(btn.getAttribute("data-cal-add-date"));
      });
    });
  }

