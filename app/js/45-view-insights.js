  // --- View C: Insights, Vendor Folio & Phased Savings Studio (2A Normalized + 4A Scoped) ---
  function buildMiniSparkline(history, strokeColor, fallbackDate) {
    if (!history || history.length < 2) {
      return fallbackDate ? `<span style="font-size:11px;color:var(--ink-3)" class="num">${esc(fallbackDate)}</span>` : "";
    }
    const vals = history.slice(-8).map((h) => h.cents || 0);
    const min = Math.min(...vals);
    const max = Math.max(...vals);
    const span = max - min || 1;
    const w = 64, h = 22;
    const pts = vals.map((v, i) => `${((i / (vals.length - 1)) * w).toFixed(1)},${(h - 3 - ((v - min) / span) * (h - 6)).toFixed(1)}`).join(" ");
    const last = pts.split(" ").pop().split(",");
    return `<svg width="${w}" height="${h}" viewBox="0 0 ${w} ${h}" style="overflow:visible"><polyline fill="none" stroke="${strokeColor}" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" points="${pts}"/><circle cx="${last[0]}" cy="${last[1]}" r="3" fill="${strokeColor}"/></svg>`;
  }

  function itemMatchesInsightsScope(it, scope, excludeReimbursed) {
    if (it.status_flags?.is_csv_statement) return false;
    const amt = it.amount_fact?.value;
    if (!amt?.amount_text || amountToCents(amt.amount_text) <= 0) return false;
    const ann = it.annotation || {};
    const kind = ann.asset_kind || "general";
    if (excludeReimbursed && ann.reimburse_status === "reimbursed") return false;
    if (scope === "subscription") return kind === "subscription";
    if (scope === "one_time") return kind === "license" || kind === "hardware" || kind === "general";
    if (scope === "reimbursable") return kind === "reimbursable" || (ann.reimburse_status && ann.reimburse_status !== "none");
    return true;
  }

  function renderInsightsPane(ws) {
    const pane = $("pane-insights");
    const baseCur = effectiveBaseCurrency(ws);
    const curList = vaultDistinctCurrencies(ws);
    const allPaidItems = (ws.items || []).filter((i) => !i.status_flags?.is_csv_statement && i.amount_fact?.value?.amount_text && amountToCents(i.amount_fact.value.amount_text) > 0);
    if (!allPaidItems.length && !(ws.subscriptions || []).length) {
      pane.innerHTML = `<div class="empty-gallery"><h3>录入几笔账单后，这里会显示统计</h3><p>按主币种统一汇总分类占比、月度趋势、商家累计，以及取消订阅试算。</p></div>`;
      return;
    }

    const scope = state.insightsScope || ws.preferences?.insights_default_scope || "subscription";
    state.insightsScope = scope;
    if (state.insightsCurrency !== "ALL" && !curList.includes(state.insightsCurrency)) {
      state.insightsCurrency = "ALL";
    }
    const isUnified = state.insightsCurrency === "ALL";
    const displayCur = isUnified ? baseCur : state.insightsCurrency;
    if (state.activeNav === "insights") markScene(`insights|${scope}|${state.insightsCurrency}|${baseCur}`);

    const scopedItems = allPaidItems.filter((it) => {
      if (!itemMatchesInsightsScope(it, scope, state.insightsExcludeReimbursed)) return false;
      if (!isUnified && it.amount_fact.value.currency !== displayCur) return false;
      return true;
    });

    // 统一按 displayCur 聚合分类、月份、账号与商家（支持实时切范围与排除已报销）
    const catMap = new Map();
    const accMap = new Map();
    const monthMap = new Map();
    const vendorMap = new Map();
    let scopedTotalCents = 0;
    let scopedHasForeign = false;

    for (const it of scopedItems) {
      const ann = it.annotation || {};
      const sub = subscriptionOfItem(it);
      const amt = it.amount_fact.value;
      const rawCents = amountToCents(amt.amount_text);
      const c = isUnified ? convertCents(rawCents, amt.currency, displayCur) : rawCents;
      if (c === null) continue;
      if (isUnified && amt.currency !== displayCur) scopedHasForeign = true;
      scopedTotalCents += c;

      const cat = sub?.category || ann.category || "未分类";
      catMap.set(cat, (catMap.get(cat) || 0) + c);

      const acc = sub?.account_label || ann.account_label || "未分组";
      const prevAcc = accMap.get(acc) || { name: acc, cents: 0, count: 0 };
      prevAcc.cents += c;
      prevAcc.count += 1;
      accMap.set(acc, prevAcc);

      const dStr = itemDate(it);
      if (dStr && /^\d{4}-\d{2}/.test(dStr)) {
        const ym = dStr.slice(0, 7);
        monthMap.set(ym, (monthMap.get(ym) || 0) + c);
      }

      const vendor = sub?.vendor || ann.vendor || it.display_name;
      const prevV = vendorMap.get(vendor) || {
        vendor,
        cents: 0,
        bill_count: 0,
        asset_kind: ann.asset_kind || "general",
        accounts: new Set(),
        history: [],
        latest_date: "",
        price_drift: null,
      };
      prevV.cents += c;
      prevV.bill_count += 1;
      if (sub?.account_label || ann.account_label) prevV.accounts.add(sub?.account_label || ann.account_label);
      if (dStr) {
        prevV.history.push({ date: dStr, cents: c });
        if (dStr > prevV.latest_date) prevV.latest_date = dStr;
      }
      if (it.price_drift && !prevV.price_drift) prevV.price_drift = it.price_drift;
      vendorMap.set(vendor, prevV);
    }

    const catRows = [...catMap.entries()].map(([name, cents]) => ({ name, cents, amount_text: centsToText(cents) })).sort((a, b) => b.cents - a.cents);
    const accRows = [...accMap.values()].map((r) => ({ ...r, amount_text: centsToText(r.cents) })).sort((a, b) => b.cents - a.cents);
    const monthRows = [...monthMap.entries()].sort((a, b) => a[0].localeCompare(b[0])).map(([month, cents]) => ({ month, cents, amount_text: centsToText(cents) }));
    const vendorRows = [...vendorMap.values()]
      .map((v) => ({
        ...v,
        accounts: [...v.accounts],
        total_text: centsToText(v.cents),
        history: v.history.sort((a, b) => a.date.localeCompare(b.date)),
      }))
      .sort((a, b) => b.cents - a.cents);

    // 订阅常态指标 & 待报销指标
    const activeSubGroups = (state.groups || []).filter((g) => g.kind === "subscription" && g.isActive && (isUnified || g.currency === displayCur));
    const recSummary = normalizedRecurringSummary(activeSubGroups, displayCur);
    const reimbPendingEntries = {};
    for (const it of allPaidItems) {
      const st = reimbStatusOf(it);
      if (st && st !== "reimbursed") {
        const a = it.amount_fact.value;
        if (!isUnified && a.currency !== displayCur) continue;
        reimbPendingEntries[a.currency] = (reimbPendingEntries[a.currency] || 0) + amountToCents(a.amount_text);
      }
    }
    const normReimbPend = sumNormalizedEntries(Object.entries(reimbPendingEntries), displayCur);

    const approxPrefix = (foreign) => (isUnified && foreign ? "≈ " : "");
    const kpiHtml = scope === "subscription"
      ? `
        <div class="ins-kpis-grid">
          <div class="ins-kpi-card">
            <span class="ins-kpi-k">当期订阅月均（${esc(displayCur)}）</span>
            <span class="ins-kpi-v sensitive">${esc(approxPrefix(recSummary.hasForeign))}${esc(formatMoneyShort(displayCur, centsToText(recSummary.currentMonthlyCents)))}</span>
            <span class="ins-kpi-sub">${activeSubGroups.length} 项在订订阅</span>
          </div>
          <div class="ins-kpi-card">
            <span class="ins-kpi-k">优惠后常态月均</span>
            <span class="ins-kpi-v sensitive">${esc(approxPrefix(recSummary.hasForeign))}${esc(formatMoneyShort(displayCur, centsToText(recSummary.regularMonthlyCents)))}</span>
            <span class="ins-kpi-sub">${recSummary.regularMonthlyCents > recSummary.currentMonthlyCents ? `比当期高 ${formatMoneyShort(displayCur, centsToText(recSummary.regularMonthlyCents - recSummary.currentMonthlyCents))}/月` : "当前均为常态价"}</span>
          </div>
          <div class="ins-kpi-card">
            <span class="ins-kpi-k">未来 12 个月预计</span>
            <span class="ins-kpi-v sensitive">${esc(approxPrefix(recSummary.hasForeign))}${esc(formatMoneyShort(displayCur, centsToText(recSummary.forward12mCents)))}</span>
            <span class="ins-kpi-sub">已含优惠到期与个人分摊</span>
          </div>
          <div class="ins-kpi-card">
            <span class="ins-kpi-k">订阅历史已录合计</span>
            <span class="ins-kpi-v sensitive">${esc(approxPrefix(scopedHasForeign))}${esc(formatMoneyShort(displayCur, centsToText(scopedTotalCents)))}</span>
            <span class="ins-kpi-sub">共 ${scopedItems.length} 笔已录账单</span>
          </div>
        </div>
      `
      : `
        <div class="ins-kpis-grid">
          <div class="ins-kpi-card">
            <span class="ins-kpi-k">当前范围合计（${esc(displayCur)}）</span>
            <span class="ins-kpi-v sensitive">${esc(approxPrefix(scopedHasForeign))}${esc(formatMoneyShort(displayCur, centsToText(scopedTotalCents)))}</span>
            <span class="ins-kpi-sub">共 ${scopedItems.length} 笔记录</span>
          </div>
          <div class="ins-kpi-card">
            <span class="ins-kpi-k">在订订阅月均</span>
            <span class="ins-kpi-v sensitive">${esc(approxPrefix(recSummary.hasForeign))}${esc(formatMoneyShort(displayCur, centsToText(recSummary.currentMonthlyCents)))}</span>
            <span class="ins-kpi-sub">${activeSubGroups.length} 项在订</span>
          </div>
          <div class="ins-kpi-card">
            <span class="ins-kpi-k">未来 12 月订阅预计</span>
            <span class="ins-kpi-v sensitive">${esc(approxPrefix(recSummary.hasForeign))}${esc(formatMoneyShort(displayCur, centsToText(recSummary.forward12mCents)))}</span>
            <span class="ins-kpi-sub">仅统计在订周期订阅</span>
          </div>
          <div class="ins-kpi-card">
            <span class="ins-kpi-k">待报销 / 在途</span>
            <span class="ins-kpi-v sensitive">${esc(approxPrefix(normReimbPend.foreignConverted))}${esc(formatMoneyShort(displayCur, centsToText(normReimbPend.totalCents)))}</span>
            <span class="ins-kpi-sub">${state.insightsExcludeReimbursed ? "下方图表已排除已到账报销" : "可勾选上方「排除已报销」"}</span>
          </div>
        </div>
      `;

    const palette = getChartPalette();
    const totalCat = catRows.reduce((s, r) => s + (r.cents || 0), 0) || 1;
    const r = 66, circ = 2 * Math.PI * r;
    let offset = 0;
    const slicesSvg = catRows.map((row, idx) => {
      const frac = row.cents / totalCat;
      const dash = Math.max(2, frac * circ);
      const seg = `<circle class="donut-seg" cx="85" cy="85" r="${r}" fill="none" stroke="${palette[idx % palette.length]}" stroke-width="16" stroke-dasharray="${dash.toFixed(2)} ${(circ - dash).toFixed(2)}" stroke-dashoffset="${(-offset).toFixed(2)}" transform="rotate(-90 85 85)" data-cat-slice="${esc(row.name)}" data-cat-amt="${esc(row.amount_text)}" data-cat-pct="${Math.round(frac * 100)}" />`;
      offset += dash;
      return seg;
    }).join("");

    const legendHtml = catRows.length
      ? catRows.map((row, idx) => `
        <div class="legend-row" tabindex="0" role="button" data-jump-cat="${esc(row.name)}">
          <div class="legend-l"><span class="swatch" style="background:${palette[idx % palette.length]}"></span><span>${esc(row.name)}</span></div>
          <strong class="sensitive num">${esc(approxPrefix(scopedHasForeign))}${esc(formatMoneyShort(displayCur, row.amount_text))} · ${Math.round((row.cents / totalCat) * 100)}%</strong>
        </div>
      `).join("")
      : `<p class="folio-p">当前筛选范围内暂无分类支出。</p>`;

    const maxMonth = Math.max(...monthRows.map((m) => m.cents || 0), 1);
    const barsHtml = monthRows.length === 0
      ? `<p class="folio-p" style="margin-top:12px">当前范围内暂无带日期的月度支出记录。</p>`
      : `<div class="bars-row">${monthRows.slice(-10).map((m) => `
          <div class="bar-col">
            <span class="bar-num sensitive">${esc(formatMoneyShort(displayCur, m.amount_text))}</span>
            <div class="bar-fill" style="height:${Math.max(8, Math.round((m.cents / maxMonth) * 86))}px"></div>
            <span class="bar-lbl">${esc(m.month)}</span>
          </div>
        `).join("")}</div>`;

    const totalAcc = accRows.reduce((s, r) => s + (r.cents || 0), 0) || 1;
    const allocSegs = accRows.map((row, idx) => `<div class="alloc-seg" style="width:${Math.max(4, Math.round((row.cents / totalAcc) * 100))}%;background:${palette[(idx + 1) % palette.length]}"></div>`).join("");
    const accLegend = accRows.map((row, idx) => `
      <div class="legend-row" tabindex="0" role="button" data-jump-acc="${esc(row.name)}">
        <div class="legend-l"><span class="swatch" style="background:${palette[(idx + 1) % palette.length]}"></span><span class="sensitive">${esc(row.name)}（${row.count} 笔）</span></div>
        <strong class="sensitive num">${esc(approxPrefix(scopedHasForeign))}${esc(formatMoneyShort(displayCur, row.amount_text))} · ${Math.round((row.cents / totalAcc) * 100)}%</strong>
      </div>
    `).join("");

    const portfolioHtml = vendorRows.length === 0 ? "" : `
      <div class="folio-card pad-24">
        <h3 class="folio-h3">按商家排行（${esc(displayCur)}）</h3>
        <p class="folio-p" style="margin-top:2px">点击商家卡片，可筛选该商家的所有记录</p>
        <div class="vendor-grid">
          ${vendorRows.map((vp) => {
            const brand = brandStyleFor(vp.vendor);
            const km = ASSET_KIND_META[vp.asset_kind] || ASSET_KIND_META.general;
            const drift = vp.price_drift;
            const badge = drift
              ? `<span class="micro-pill ${drift.direction === "up" ? "rose" : "green"}">${drift.direction === "up" ? `+${Math.abs(drift.pct_change)}%` : `-${Math.abs(drift.pct_change)}%`}</span>`
              : `<span class="micro-pill ${km.pill}">${esc(km.label)}</span>`;
            const spark = buildMiniSparkline(vp.history || [], drift?.direction === "up" ? "var(--rose)" : "var(--blue)", vp.latest_date);
            return `
              <div class="vendor-tile" tabindex="0" role="button" data-jump-vendor="${esc(vp.vendor)}">
                <div class="vt-head">
                  <div class="vt-id">
                    <div class="brand-badge brand-badge-sm" style="background:${brand.bg}">${esc(brand.mark)}</div>
                    <div style="min-width:0">
                      <div class="vt-name">${esc(vp.vendor)}</div>
                      <div class="vt-sub sensitive">${vp.bill_count} 笔${vp.accounts.length ? ` · ${esc(vp.accounts.join(" / "))}` : ""}</div>
                    </div>
                  </div>
                  ${badge}
                </div>
                <div class="vt-foot">
                  <div>
                    <div style="font-size:11px;color:var(--ink-3)">累计支出</div>
                    <div class="vt-ltv sensitive">${renderEditorialMoney(displayCur, vp.total_text, false)}</div>
                  </div>
                  ${spark}
                </div>
              </div>
            `;
          }).join("")}
        </div>
      </div>
    `;

    // 取消订阅试算：消费活跃订阅计划，按未来 12 个月阶段现金流精确计算，并自动剔除已取消/已暂停项
    const simSubs = activeSubGroups.filter((g) => (g.forward12mCents || 0) > 0);
    const saveByCur = {};
    const cutList = [];
    let simAnyForeign = false;
    const simRows = simSubs.map((g) => {
      const sub = g.sub;
      const it = g.latest;
      const ann = it?.annotation || {};
      const itemCur = g.currency || "CNY";
      const yrCents = g.forward12mCents || 0;
      const simId = g.subscriptionId || it.source_id;
      const isCut = state.simCutIds.has(simId);
      if (isUnified && itemCur !== displayCur) simAnyForeign = true;
      const vendorName = sub?.vendor || ann.vendor || it.display_name;
      const accLbl = sub?.account_label || ann.account_label || "";
      const planLbl = sub?.plan_name || ann.plan_name || "";
      const cycLbl = formatCycleLabel(sub?.billing_cycle || ann.billing_cycle, sub?.cadence_unit, sub?.cadence_count);
      const yrEquiv = isUnified && itemCur !== displayCur ? formatNormalizedEquiv(itemCur, centsToText(yrCents), displayCur) : "";

      let scheduleDesc = `${formatMoneyShort(itemCur, g.amount?.amount_text || "0.00")} / ${cycLbl}`;
      if (sub?.current_phase && sub?.next_phase && (sub.current_phase.phase_kind === "promo" || sub.current_phase.phase_kind === "trial")) {
        const trans = sub.phase_transition_date ? sub.phase_transition_date.slice(5).replace("-", "/") : "";
        scheduleDesc = `${formatMoneyShort(sub.current_phase.currency || itemCur, sub.current_phase.amount_text)} → ${trans ? `${trans} 起 ` : ""}${formatMoneyShort(sub.next_phase.currency || itemCur, sub.next_phase.amount_text)}/${cycLbl}`;
      }
      const shareTag = sub && typeof sub.personal_share_ratio === "number" && sub.personal_share_ratio < 0.999
        ? ` · 个人 ${Math.round(sub.personal_share_ratio * 100)}%`
        : "";
      const subTag = [accLbl, planLbl].filter(Boolean).join(" · ");

      if (isCut) {
        saveByCur[itemCur] = (saveByCur[itemCur] || 0) + yrCents;
        cutList.push(`${vendorName}${accLbl ? ` [${accLbl}]` : ""}（${scheduleDesc}，未来 12 月 ${formatMoney(itemCur, centsToText(yrCents))}）`);
      }
      return `
        <div class="sim-row ${isCut ? "cut" : ""}">
          <div style="min-width:0">
            <div class="sim-title" style="font-weight:700;font-size:13.5px">${esc(vendorName)}</div>
            <div style="font-size:12px;color:var(--ink-3)" class="sensitive num">${esc(scheduleDesc)} · 未来 12 月 ${esc(formatMoneyShort(itemCur, centsToText(yrCents)))}${yrEquiv ? `（${esc(yrEquiv)}）` : ""}${esc(shareTag)}${subTag ? ` · ${esc(subTag)}` : ""}</div>
          </div>
          <label class="ios-switch"><input type="checkbox" aria-label="试算取消 ${esc(vendorName)}" data-sim-sid="${esc(simId)}" data-sim-cur="${esc(itemCur)}" ${isCut ? "checked" : ""}><span class="ios-slider"></span></label>
        </div>
      `;
    }).join("");

    const saveEntries = Object.entries(saveByCur).filter(([, c]) => c > 0);
    const normSave = sumNormalizedEntries(saveEntries, displayCur);
    const simFigureHtml = `<div class="sim-figure sensitive">未来 12 月预计少花 ${normSave.foreignConverted ? "≈ " : ""}<span data-countup="sim-${esc(displayCur)}" data-cur="${esc(displayCur)}" data-code="1" data-cents="${normSave.totalCents}">${renderEditorialMoney(displayCur, centsToText(normSave.totalCents), true)}</span></div>`;
    const simNoteParts = [];
    if (cutList.length > 0) {
      simNoteParts.push(`折合每月少花 ${normSave.foreignConverted ? "≈ " : ""}${formatMoneyShort(displayCur, centsToText(Math.round(normSave.totalCents / 12)))}（已选 ${cutList.length} 项）`);
      if (normSave.foreignConverted) {
        simNoteParts.push(`原币种：${saveEntries.map(([c, v]) => formatMoney(c, centsToText(v))).join(" + ")}`);
      }
    } else {
      simNoteParts.push("勾选右侧在订订阅，按真实阶段价格算算未来 12 个月能少花多少");
    }
    const simFxNote = simAnyForeign && isUnified ? `<div style="font-size:11.5px;color:var(--ink-3)">${esc(fxDisclosureCopy())}</div>` : "";

    const curSelectOpts = [
      `<option value="ALL" ${isUnified ? "selected" : ""}>全部币种（折合 ${esc(baseCur)}）</option>`,
      ...curList.map((c) => `<option value="${esc(c)}" ${state.insightsCurrency === c ? "selected" : ""}>仅 ${esc(c)} · ${esc(CURRENCY_NAMES[c] || c)}</option>`),
    ].join("");

    pane.innerHTML = `
      <div class="insights-stack">
        <div class="ins-toolbar">
          <div class="ins-toolbar-left">
            <div class="seg-pill compact" role="tablist" aria-label="统计资产范围">
              <button type="button" class="seg-btn ${scope === "subscription" ? "active" : ""}" data-ins-scope="subscription">周期订阅</button>
              <button type="button" class="seg-btn ${scope === "all" ? "active" : ""}" data-ins-scope="all">全部资产</button>
              <button type="button" class="seg-btn ${scope === "one_time" ? "active" : ""}" data-ins-scope="one_time">买断与硬件</button>
              <button type="button" class="seg-btn ${scope === "reimbursable" ? "active" : ""}" data-ins-scope="reimbursable">报销</button>
            </div>
            ${scope !== "reimbursable" ? `
              <label class="check-row compact">
                <input id="chk-ins-excl-reimb" type="checkbox" ${state.insightsExcludeReimbursed ? "checked" : ""}>
                <span>排除已报销</span>
              </label>
            ` : ""}
          </div>
          <div class="ins-toolbar-right">
            <select id="ins-cur-select" class="ghost-select" aria-label="统计币种口径">${curSelectOpts}</select>
            <button type="button" class="fx-rate-btn" data-open-fx title="设置主币种与本地离线汇率">${ICO.fx} 汇率</button>
          </div>
        </div>

        ${kpiHtml}

        <div class="insights-top-grid">
          <div class="folio-card pad-24">
            <h3 class="folio-h3">分类占比（${esc(displayCur)}）</h3>
            <div class="donut-wrap">
              <div class="donut-box">
                <svg viewBox="0 0 170 170" width="170" height="170">${slicesSvg}</svg>
                <div class="donut-center">
                  <div id="donut-center-label" class="donut-center-k">${esc(displayCur)} 总额</div>
                  <div id="donut-center-val" class="donut-center-v sensitive">${esc(formatMoneyShort(displayCur, centsToText(scopedTotalCents)))}</div>
                </div>
              </div>
              <div class="legend-list">${legendHtml}</div>
            </div>
          </div>

          <div class="folio-card pad-24">
            <h3 class="folio-h3">月度支出与账号分布（${esc(displayCur)}）</h3>
            ${barsHtml}
            ${accRows.length ? `<div class="alloc-bar">${allocSegs}</div><div class="legend-list">${accLegend}</div>` : ""}
          </div>
        </div>

        ${portfolioHtml}

        <div class="sim-studio">
          <div class="sim-side">
            <div class="sim-scope-row">
              <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap">
                <h3 class="folio-h3" style="margin:0">取消订阅试算</h3>
                <span class="micro-pill slate">仅试算，不修改账本</span>
              </div>
            </div>
            ${simFigureHtml}
            <div class="folio-p sensitive">${esc(simNoteParts.join(" · "))}</div>
            ${simFxNote}
            <div class="btn-row" style="margin-top:4px">
              <button type="button" id="btn-sim-copy" class="btn btn-ink btn-sm" ${cutList.length === 0 ? "disabled" : ""}>复制清单 (${cutList.length})</button>
              <button type="button" id="btn-sim-reset" class="btn btn-soft btn-sm" ${cutList.length === 0 ? "disabled" : ""}>重置</button>
            </div>
          </div>
          <div>
            ${simSubs.length ? `<div class="sim-grid">${simRows}</div>` : `<p class="folio-p">当前没有在订周期订阅可供试算。</p>`}
          </div>
        </div>
      </div>
    `;

    runCountUps(pane);
    assignStagger(pane);
    bindFxQuickControls(pane);

    pane.querySelectorAll("[data-ins-scope]").forEach((b) => b.addEventListener("click", () => {
      const nextScope = b.getAttribute("data-ins-scope");
      if (!nextScope || nextScope === state.insightsScope) return;
      state.insightsScope = nextScope;
      renderInsightsPane(ws);
      persistVaultPreferences({ insights_default_scope: nextScope }, { silent: true }).catch(() => {});
    }));
    $("chk-ins-excl-reimb")?.addEventListener("change", (e) => {
      state.insightsExcludeReimbursed = e.target.checked;
      renderInsightsPane(ws);
    });
    $("ins-cur-select")?.addEventListener("change", (e) => {
      state.insightsCurrency = e.target.value || "ALL";
      renderInsightsPane(ws);
    });

    const slices = [...pane.querySelectorAll("[data-cat-slice]")];
    const catLegends = [...pane.querySelectorAll("[data-jump-cat]")];
    const highlightCat = (catName) => {
      slices.forEach((s) => {
        const hit = s.getAttribute("data-cat-slice") === catName;
        s.classList.toggle("is-hover", Boolean(catName && hit));
        s.classList.toggle("dimmed", Boolean(catName && !hit));
        if (hit) {
          $("donut-center-label").textContent = `${catName} · ${s.getAttribute("data-cat-pct")}%`;
          $("donut-center-val").textContent = formatMoneyShort(displayCur, s.getAttribute("data-cat-amt"));
        }
      });
      catLegends.forEach((r) => r.classList.toggle("is-hover", Boolean(catName && r.getAttribute("data-jump-cat") === catName)));
      if (!catName) {
        $("donut-center-label").textContent = `${displayCur} 总额`;
        $("donut-center-val").textContent = formatMoneyShort(displayCur, centsToText(scopedTotalCents));
      }
    };
    slices.forEach((c) => {
      c.addEventListener("mouseenter", () => highlightCat(c.getAttribute("data-cat-slice")));
      c.addEventListener("mouseleave", () => highlightCat(""));
      c.addEventListener("click", () => {
        state.categoryFilter = c.getAttribute("data-cat-slice");
        state.currencyFilter = isUnified ? "" : displayCur;
        navigateTo("assets", scope === "subscription" ? "subscription" : "all");
      });
    });
    catLegends.forEach((r) => {
      const jump = () => {
        state.categoryFilter = r.getAttribute("data-jump-cat");
        state.currencyFilter = isUnified ? "" : displayCur;
        navigateTo("assets", scope === "subscription" ? "subscription" : "all");
      };
      r.addEventListener("mouseenter", () => highlightCat(r.getAttribute("data-jump-cat")));
      r.addEventListener("mouseleave", () => highlightCat(""));
      r.addEventListener("click", jump);
      r.addEventListener("keydown", (e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); jump(); } });
    });
    pane.querySelectorAll("[data-jump-acc]").forEach((r) => {
      const jump = () => {
        const a = r.getAttribute("data-jump-acc");
        state.accountFilter = a === "未分组" ? UNGROUPED_ACCOUNT : a;
        syncAccountDropdown(ws);
        navigateTo("assets", "all");
      };
      r.addEventListener("click", jump);
      r.addEventListener("keydown", (e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); jump(); } });
    });
    pane.querySelectorAll("[data-jump-vendor]").forEach((t) => {
      const jump = () => {
        const v = t.getAttribute("data-jump-vendor") || "";
        state.searchQuery = v;
        if ($("search-box")) $("search-box").value = v;
        navigateTo("assets", "all");
      };
      t.addEventListener("click", jump);
      t.addEventListener("keydown", (e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); jump(); } });
    });
    pane.querySelectorAll("[data-sim-sid]").forEach((chk) => chk.addEventListener("change", () => {
      const sid = chk.getAttribute("data-sim-sid");
      const simCur = chk.getAttribute("data-sim-cur") || displayCur;
      if (chk.checked) {
        state.simCutIds.add(sid);
        burstFrom(chk.closest(".ios-switch"), { count: 12, shape: "coin", spread: 1.6, symbol: coinSymbol(simCur) });
      } else state.simCutIds.delete(sid);
      renderInsightsPane(ws);
    }));
    if ($("btn-sim-reset")) $("btn-sim-reset").addEventListener("click", () => { state.simCutIds.clear(); renderInsightsPane(ws); });
    if ($("btn-sim-copy")) $("btn-sim-copy").addEventListener("click", async () => {
      const exactLine = saveEntries.map(([c, v]) => formatMoney(c, centsToText(v))).join(" + ");
      const normLine = normSave.foreignConverted
        ? `\n主币种约合少花：≈ ${formatMoney(displayCur, centsToText(normSave.totalCents))}（${fxDisclosureCopy()}）`
        : "";
      const text = `【SubVault 待取消订阅清单】\n未来 12 个月预计少花：${exactLine}${normLine}\n` + cutList.map((n, i) => `${i + 1}. ${n}`).join("\n");
      try { await navigator.clipboard.writeText(text); showToast("已复制清单", "ok"); }
      catch (_) { downloadTextFile("subvault-cancel-plan.txt", text); }
    });
  }

