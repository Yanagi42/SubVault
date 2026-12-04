  // --- View A: Editorial Hero + Tactile Object Gallery ---
  function renderAssetsPane(ws) {
    if (state.activeNav === "assets") markScene(`assets|${state.collection}|${state.viewMode}`);
    const demoCount = ws.vault?.demo_count || 0;
    const demoBar = $("demo-notice-bar");
    if (demoCount > 0) {
      $("demo-notice-msg").textContent = `当前有 ${demoCount} 条示例数据，可随时清除，不会影响你自己的账单。`;
      demoBar.classList.remove("hidden");
    } else {
      demoBar.classList.add("hidden");
    }

    const hasItems = (ws.items || []).length > 0;
    $("collection-bar").classList.toggle("hidden", !hasItems);
    renderEditorialHero(ws);

    document.querySelectorAll("[data-collection]").forEach((b) => {
      b.classList.toggle("active", b.getAttribute("data-collection") === state.collection);
    });
    document.querySelectorAll("[data-view-mode]").forEach((b) => {
      b.classList.toggle("active", b.getAttribute("data-view-mode") === state.viewMode);
    });
    const viewToggleEl = document.querySelector(".view-toggle");
    if (viewToggleEl) viewToggleEl.classList.toggle("hidden", state.collection === "csv");
    syncAccountDropdown(ws);

    // Active filter chips
    const chips = [];
    if (state.accountFilter === UNGROUPED_ACCOUNT) chips.push(`<span class="active-chip">账号：未分组 <button type="button" data-clear-f="account">×</button></span>`);
    if (state.categoryFilter) chips.push(`<span class="active-chip">分类：${esc(state.categoryFilter)} <button type="button" data-clear-f="category">×</button></span>`);
    if (state.currencyFilter) chips.push(`<span class="active-chip">币种：${esc(state.currencyFilter)} <button type="button" data-clear-f="currency">×</button></span>`);
    const chipBox = $("active-filter-chips");
    chipBox.innerHTML = chips.join("");
    chipBox.querySelectorAll("[data-clear-f]").forEach((b) => {
      b.addEventListener("click", () => {
        const k = b.getAttribute("data-clear-f");
        if (k === "account") state.accountFilter = "";
        if (k === "category") state.categoryFilter = "";
        if (k === "currency") state.currencyFilter = "";
        renderAssetsPane(ws);
      });
    });

    const stage = $("ledger-stage");
    const list = filteredItems(ws);

    if (list.length === 0) {
      if (!hasItems) {
        stage.innerHTML = `
          <div class="empty-gallery">
            ${VAULT_ART}
            <h3>小金库还空着</h3>
            <p>把 PDF 发票、邮件 HTML / EML、支付宝 / 微信 CSV / XLSX 或收据截图拖进窗口，它们会一张张飞进来；也可以直接手动记一笔。</p>
            <div class="btn-row" style="justify-content:center">
              <button type="button" id="btn-empty-import" class="btn btn-ink btn-sm">选择文件导入</button>
              <button type="button" id="btn-empty-manual" class="btn btn-soft btn-sm">记一笔</button>
              <button type="button" id="btn-load-demo-pack" class="btn btn-ghost btn-sm">加载示例数据（可随时清除）</button>
            </div>
          </div>
        `;
        $("btn-empty-import").addEventListener("click", (e) => {
          state.importOrigin = importOriginFor(e.currentTarget);
          $("file-picker-input").click();
        });
        $("btn-empty-manual").addEventListener("click", openManualModal);
        const demoBtn = $("btn-load-demo-pack");
        demoBtn.addEventListener("click", async () => {
          demoBtn.disabled = true;
          demoBtn.textContent = "加载中…";
          try {
            const snap = await api("POST", "/api/import-demo-pack", { today: localTodayStr() });
            state.workspace = snap;
            renderWorkspace();
            launchConfetti({ count: 80 });
            showToast("示例数据已就位，顶部可随时清除", "ok");
          } catch (err) {
            showToast(err.message, "error");
            demoBtn.disabled = false;
            demoBtn.textContent = "加载示例数据（可随时清除）";
          }
        });
      } else {
        stage.innerHTML = `
          <div class="empty-gallery">
            <h3>没有找到匹配的记录</h3>
            <p>换个关键词，或者切回「全部」查看。</p>
            <button type="button" id="btn-reset-filters" class="btn btn-soft btn-sm">查看全部</button>
          </div>
        `;
        $("btn-reset-filters").addEventListener("click", () => {
          state.searchQuery = "";
          $("search-box").value = "";
          state.accountFilter = "";
          state.currencyFilter = "";
          state.categoryFilter = "";
          state.collection = "all";
          renderWorkspace();
        });
      }
      return;
    }

    if (state.collection === "csv") {
      renderCsvWorkspace(list, stage);
    } else if (state.collection === "reimbursable" && state.viewMode === "cards") {
      renderReimburseKanban(list, stage);
    } else if (state.viewMode === "cards") {
      renderObjectGallery(list, stage);
    } else {
      renderTableView(list, stage);
    }
    assignStagger(stage);
  }

  function renderFocusedContextStrip(ws, hero) {
    const items = ws.items || [];
    const col = state.collection;
    const baseCur = effectiveBaseCurrency(ws);
    const fmtNormPair = (byCur, suffix = "") => {
      const entries = Object.entries(byCur).filter(([, c]) => c > 0);
      if (!entries.length) return { main: "—", sub: "" };
      const res = sumNormalizedEntries(entries, baseCur);
      if (!res.convertedCount) return { main: entries.map(([c, v]) => formatMoneyShort(c, centsToText(v)) + suffix).join(" + "), sub: "" };
      const main = `${res.foreignConverted ? "≈ " : ""}${formatMoneyShort(baseCur, centsToText(res.totalCents))}${suffix}`;
      const sub = res.foreignConverted ? `原币种：${entries.map(([c, v]) => formatMoneyShort(c, centsToText(v)) + suffix).join(" + ")}` : "";
      return { main, sub };
    };
    hero.classList.add("single-col");

    if (col === "hardware") {
      const hws = items.filter((i) => i.annotation?.asset_kind === "hardware");
      const byCur = {};
      const cpdByCur = {};
      let nearest = null;
      for (const it of hws) {
        const amt = it.amount_fact?.value;
        if (amt?.amount_text) {
          byCur[amt.currency] = (byCur[amt.currency] || 0) + amountToCents(amt.amount_text);
          const cpd = costPerDayInfo(it.annotation?.bill_date, amt.currency, amt.amount_text);
          if (cpd) {
            const perDay = Math.max(1, Math.round(amountToCents(amt.amount_text) / cpd.daysUsed));
            cpdByCur[amt.currency] = (cpdByCur[amt.currency] || 0) + perDay;
          }
        }
        const w = warrantyInfo(it.annotation?.bill_date, it.annotation?.warranty_end);
        if (w && w.daysLeft >= 0 && (!nearest || w.daysLeft < nearest.daysLeft)) {
          nearest = { vendor: it.annotation?.vendor || it.display_name, daysLeft: w.daysLeft };
        }
      }
      const tot = fmtNormPair(byCur);
      const cpd = fmtNormPair(cpdByCur, "/天");
      hero.innerHTML = `
        <div class="context-strip">
          <div class="ctx-title-group">
            <div class="ctx-title">硬件与保修</div>
            <div class="ctx-sub">${nearest ? `最近到期：${esc(nearest.vendor)}（还剩 ${nearest.daysLeft} 天）` : "记录购机发票、保修截止日与每日折算成本"}</div>
          </div>
          <div class="ctx-metrics">
            <div class="ctx-metric"><span class="ctx-k">设备数</span><span class="ctx-v">${hws.length} 台</span></div>
            <div class="ctx-metric"><span class="ctx-k">硬件合计（${esc(baseCur)}）</span><span class="ctx-v sensitive">${esc(tot.main)}</span>${tot.sub ? `<span class="ctx-equiv sensitive">${esc(tot.sub)}</span>` : ""}</div>
            <div class="ctx-metric"><span class="ctx-k">合计日均成本</span><span class="ctx-v sensitive">${esc(cpd.main)}</span>${cpd.sub ? `<span class="ctx-equiv sensitive">${esc(cpd.sub)}</span>` : ""}</div>
          </div>
        </div>
      `;
      return;
    }

    if (col === "license") {
      const lics = items.filter((i) => i.annotation?.asset_kind === "license");
      const keyCount = lics.filter((i) => i.annotation?.license_key).length;
      const byCur = {};
      for (const it of lics) {
        const amt = it.amount_fact?.value;
        if (amt?.amount_text) byCur[amt.currency] = (byCur[amt.currency] || 0) + amountToCents(amt.amount_text);
      }
      const tot = fmtNormPair(byCur);
      hero.innerHTML = `
        <div class="context-strip">
          <div class="ctx-title-group">
            <div class="ctx-title">买断软件与密钥</div>
            <div class="ctx-sub">激活密钥单独加密保存在本地，导出表格时自动略过</div>
          </div>
          <div class="ctx-metrics">
            <div class="ctx-metric"><span class="ctx-k">买断软件</span><span class="ctx-v">${lics.length} 款</span></div>
            <div class="ctx-metric"><span class="ctx-k">已存密钥</span><span class="ctx-v">${keyCount} 个</span></div>
            <div class="ctx-metric"><span class="ctx-k">买断合计（${esc(baseCur)}）</span><span class="ctx-v sensitive">${esc(tot.main)}</span>${tot.sub ? `<span class="ctx-equiv sensitive">${esc(tot.sub)}</span>` : ""}</div>
          </div>
        </div>
      `;
      return;
    }

    if (col === "reimbursable") {
      const pend = {};
      const done = {};
      let pendN = 0;
      let doneN = 0;
      for (const it of items) {
        const st = reimbStatusOf(it);
        if (!st) continue;
        const a = it.amount_fact?.value;
        const c = a?.amount_text ? amountToCents(a.amount_text) : 0;
        if (st === "reimbursed") { doneN += 1; if (c) done[a.currency] = (done[a.currency] || 0) + c; }
        else { pendN += 1; if (c) pend[a.currency] = (pend[a.currency] || 0) + c; }
      }
      const pFmt = fmtNormPair(pend);
      const dFmt = fmtNormPair(done);
      hero.innerHTML = `
        <div class="context-strip">
          <div class="ctx-title-group">
            <div class="ctx-title">报销看板</div>
            <div class="ctx-sub">把票据拖到下一列推进进度，也可以点票据右下角的按钮</div>
          </div>
          <div class="ctx-metrics">
            <div class="ctx-metric"><span class="ctx-k">还在路上（${esc(baseCur)}）</span><span class="ctx-v sensitive">${esc(pFmt.main)}</span>${pFmt.sub ? `<span class="ctx-equiv sensitive">${esc(pFmt.sub)}</span>` : ""}</div>
            <div class="ctx-metric"><span class="ctx-k">进行中</span><span class="ctx-v">${pendN} 笔</span></div>
            <div class="ctx-metric"><span class="ctx-k">已到账（${esc(baseCur)}）</span><span class="ctx-v sensitive">${esc(dFmt.main)}</span>${dFmt.sub ? `<span class="ctx-equiv sensitive">${esc(dFmt.sub)}</span>` : ""}</div>
          </div>
        </div>
      `;
      return;
    }

    if (col === "subscription") {
      const subGroups = (state.groups || []).filter((g) => g.kind === "subscription");
      const activeCount = subGroups.filter((g) => g.isActive).length;
      const rec = normalizedRecurringSummary(subGroups, baseCur);
      const mMain = rec.currentMonthlyCents > 0
        ? `${rec.hasForeign ? "≈ " : ""}${formatMoneyShort(baseCur, centsToText(rec.currentMonthlyCents))}`
        : "—";
      const yMain = rec.forward12mCents > 0
        ? `${rec.hasForeign ? "≈ " : ""}${formatMoneyShort(baseCur, centsToText(rec.forward12mCents))}`
        : "—";
      const mRaw = rec.hasForeign && rec.totals.length
        ? rec.totals.map(([cur, m]) => formatMoneyShort(cur, centsToText(m))).join(" + ")
        : "";
      const yRaw = rec.regularMonthlyCents > rec.currentMonthlyCents
        ? `优惠后常态 ≈ ${formatMoneyShort(baseCur, centsToText(rec.regularMonthlyCents))}/月`
        : "";
      hero.innerHTML = `
        <div class="context-strip">
          <div class="ctx-title-group">
            <div class="ctx-title">周期订阅</div>
            <div class="ctx-sub">同一订阅的历史账单自动归集；已停用与已暂停项不计入常态月均</div>
          </div>
          <div class="ctx-metrics">
            <div class="ctx-metric"><span class="ctx-k">在订 / 全部</span><span class="ctx-v">${activeCount} / ${subGroups.length} 项</span></div>
            <div class="ctx-metric"><span class="ctx-k">当期月均（${esc(baseCur)}）</span><span class="ctx-v sensitive">${esc(mMain)}</span>${mRaw ? `<span class="ctx-equiv sensitive">${esc(mRaw)}</span>` : ""}</div>
            <div class="ctx-metric"><span class="ctx-k">未来 12 月预计</span><span class="ctx-v sensitive">${esc(yMain)}</span>${yRaw ? `<span class="ctx-equiv sensitive">${esc(yRaw)}</span>` : ""}</div>
          </div>
        </div>
      `;
      return;
    }

    // CSV view
    const csvs = items.filter((i) => i.status_flags?.is_csv_statement);
    const totalRows = csvs.reduce((s, c) => s + (c.csv_row_count || 0), 0);
    hero.innerHTML = `
      <div class="context-strip">
        <div class="ctx-title-group">
          <div class="ctx-title">CSV 流水明细</div>
          <div class="ctx-sub">可直接在下方筛选支付宝 / 微信流水，挑出订阅或重要消费一键加入账本</div>
        </div>
        <div class="ctx-metrics">
          <div class="ctx-metric"><span class="ctx-k">流水文件</span><span class="ctx-v">${csvs.length} 份</span></div>
          <div class="ctx-metric"><span class="ctx-k">解析明细</span><span class="ctx-v">${totalRows} 条</span></div>
        </div>
      </div>
    `;
  }

  function renderEditorialHero(ws) {
    const hero = $("editorial-hero");
    const items = ws.items || [];
    if (items.length === 0) {
      hero.classList.add("hidden");
      return;
    }
    hero.classList.remove("hidden");

    if (state.collection !== "all") {
      renderFocusedContextStrip(ws, hero);
      return;
    }
    hero.classList.remove("single-col");

    const baseCur = effectiveBaseCurrency(ws);
    const rec = normalizedRecurringSummary(state.groups, baseCur);
    const recorded = (ws.summary_by_currency || []).filter((c) => amountToCents(c.total_recorded) > 0);
    const billCount = recorded.reduce((s, c) => s + (c.bill_count || 0), 0);
    const normRec = sumNormalizedEntries(recorded.map((c) => [c.currency, amountToCents(c.total_recorded)]), baseCur);
    const hasForeign = hasForeignCurrency(ws) || rec.hasForeign || normRec.foreignConverted;
    const corruptedCount = getCorruptedCount(ws);

    // Build proactive Living Signals (integrity_error, trial_expiring, promo_stepup, upcoming_renewal, price_hike, warranty_expiring, reimburse)
    const rawRadar = Array.isArray(ws.asset_radar) ? [...ws.asset_radar] : [];
    if (corruptedCount > 0 && !rawRadar.some((r) => r.kind === "integrity_error")) {
      rawRadar.unshift({
        kind: "integrity_error",
        severity: "danger",
        corrupted_count: corruptedCount,
        label: `发现 ${corruptedCount} 份原件完整性异常`,
        detail: "点击前往「备份与核对」检查缺失或被篡改的原件",
      });
    }

    const signalCards = [];
    const maxSignals = Math.min(3, rawRadar.length);
    for (let idx = 0; idx < maxSignals; idx++) {
      const r = rawRadar[idx];
      if (r.kind === "integrity_error") {
        signalCards.push(`
          <button type="button" class="signal-tile danger" data-sig-nav="security">
            <div class="sig-left">
              <div class="sig-badge-box rose">${ICO.shield}</div>
              <div style="min-width:0">
                <div class="sig-title">${esc(r.label || `发现 ${r.corrupted_count || corruptedCount} 份原件校验异常`)}</div>
                <div class="sig-detail">${esc(r.detail || "请前往「备份与核对」检查原件完整性")}</div>
              </div>
            </div>
            <span style="color:var(--rose)">${ICO.arrowRight}</span>
          </button>
        `);
      } else if (r.kind === "trial_expiring") {
        const badgeCls = r.severity === "danger" || (r.days_left ?? 9) <= 2 ? "rose" : "amber";
        signalCards.push(`
          <button type="button" class="signal-tile" data-sig-idx="${idx}">
            <div class="sig-left">
              <div class="sig-badge-box ${badgeCls}">${ICO.bolt}</div>
              <div style="min-width:0">
                <div class="sig-title">${esc(r.label || `${r.vendor} 试用即将转正`)}</div>
                <div class="sig-detail sensitive">${esc(r.detail || `${r.days_left > 0 ? `${r.days_left} 天后` : "今日"}到期 · 将扣 ${formatMoneyShort(r.currency, r.next_amount_text)}`)}</div>
              </div>
            </div>
            <span style="color:var(--ink-3)">${ICO.arrowRight}</span>
          </button>
        `);
      } else if (r.kind === "promo_stepup") {
        signalCards.push(`
          <button type="button" class="signal-tile" data-sig-idx="${idx}">
            <div class="sig-left">
              <div class="sig-badge-box amber">${ICO.trendUp}</div>
              <div style="min-width:0">
                <div class="sig-title">${esc(r.label || `${r.vendor} 优惠即将恢复原价`)}</div>
                <div class="sig-detail sensitive">${esc(r.detail || `${r.days_left > 0 ? `${r.days_left} 天后` : "今日"}起 ${formatMoneyShort(r.currency, r.current_amount_text)} → ${formatMoneyShort(r.currency, r.next_amount_text)}`)}</div>
              </div>
            </div>
            <span style="color:var(--ink-3)">${ICO.arrowRight}</span>
          </button>
        `);
      } else if (r.kind === "upcoming_renewal") {
        signalCards.push(`
          <button type="button" class="signal-tile" data-sig-idx="${idx}">
            <div class="sig-left">
              <div class="sig-badge-box blue">${ICO.calendar}</div>
              <div style="min-width:0">
                <div class="sig-title">${esc(r.label || `${r.vendor} ${r.auto_renew === false ? "即将到期" : "即将扣费"}`)}</div>
                <div class="sig-detail sensitive">${esc(r.detail || `${r.days_left > 0 ? `${r.days_left} 天后` : "今日"}（${r.next_billing_date || ""}）· ${formatMoneyShort(r.currency, r.amount_text)}`)}</div>
              </div>
            </div>
            <span style="color:var(--ink-3)">${ICO.arrowRight}</span>
          </button>
        `);
      } else if (r.kind === "warranty_expiring") {
        const localDays = localCalendarDaysDiff(r.warranty_end);
        const daysLeft = localDays !== null ? localDays : r.days_left;
        const ring = renderRingGauge(Math.max(8, Math.round((Math.max(0, daysLeft) / 365) * 100)), daysLeft <= 14 ? "var(--rose)" : "var(--iris)", `${Math.max(0, daysLeft)}d`);
        signalCards.push(`
          <button type="button" class="signal-tile" data-sig-idx="${idx}">
            <div class="sig-left">
              ${ring}
              <div style="min-width:0">
                <div class="sig-title">${esc(r.vendor)} 保修提醒</div>
                <div class="sig-detail">${daysLeft > 0 ? `还剩 ${daysLeft} 天` : "今日到期"} · ${esc(r.warranty_end)} 截止</div>
              </div>
            </div>
            <span style="color:var(--ink-3)">${ICO.arrowRight}</span>
          </button>
        `);
      } else if (r.kind === "price_hike") {
        signalCards.push(`
          <button type="button" class="signal-tile" data-sig-idx="${idx}">
            <div class="sig-left">
              <div class="sig-badge-box rose">${ICO.trendUp}</div>
              <div style="min-width:0">
                <div class="sig-title">${esc(r.vendor)} 涨价 +${Math.abs(r.pct_change || 0)}%</div>
                <div class="sig-detail sensitive">${esc(r.detail)}</div>
              </div>
            </div>
            <span style="color:var(--ink-3)">${ICO.arrowRight}</span>
          </button>
        `);
      } else {
        signalCards.push(`
          <button type="button" class="signal-tile" data-sig-idx="${idx}">
            <div class="sig-left">
              <div class="sig-badge-box amber">${ICO.receipt}</div>
              <div style="min-width:0">
                <div class="sig-title sensitive">${esc(r.label)}</div>
                <div class="sig-detail">点击查看并更新报销状态</div>
              </div>
            </div>
            <span style="color:var(--ink-3)">${ICO.arrowRight}</span>
          </button>
        `);
      }
    }

    // 仅当真实 corruptedCount === 0 时才展示“原件均完整”兜底卡
    if (signalCards.length < 2 && corruptedCount === 0) {
      const v = ws.vault;
      signalCards.push(`
        <button type="button" class="signal-tile" data-sig-nav="security">
          <div class="sig-left">
            <div class="sig-badge-box green">${ICO.shield}</div>
            <div>
              <div class="sig-title">${v.source_count} 份原件均完整</div>
              <div class="sig-detail">${v.duplicate_count > 0 ? `已跳过重复 ${v.duplicate_count} 次 · ` : ""}随时可导出备份</div>
            </div>
          </div>
          <span style="color:var(--ink-3)">${ICO.arrowRight}</span>
        </button>
      `);
    }

    const hasRecurring = rec.currentMonthlyCents > 0 || rec.regularMonthlyCents > 0 || rec.forward12mCents > 0;
    const primaryNumHtml = hasRecurring
      ? `<div class="hero-headline-row">
           <div class="hero-big-num sensitive" data-countup="hero-norm-${esc(baseCur)}" data-cur="${esc(baseCur)}" data-cents="${rec.currentMonthlyCents}">${renderEditorialMoney(baseCur, centsToText(rec.currentMonthlyCents), false)}</div>
           <span class="hero-unit">/ 月${hasForeign ? `（折合 ${esc(baseCur)}）` : ""}</span>
         </div>`
      : `<div class="hero-headline-row"><div class="hero-big-num" style="color:var(--ink-3)">—</div><span class="hero-unit">暂无活跃周期订阅</span></div>`;

    const stepUpLineHtml = rec.regularMonthlyCents > rec.currentMonthlyCents
      ? `<div class="hero-stepup-line sensitive">优惠 / 试用结束后常态约 ${esc(formatMoneyShort(baseCur, centsToText(rec.regularMonthlyCents)))} / 月</div>`
      : "";

    const dailyCents = Math.max(1, Math.round(rec.forward12mCents / 365));
    const yearLine = hasRecurring
      ? `未来 12 个月预计 <strong class="sensitive">${esc(formatMoneyShort(baseCur, centsToText(rec.forward12mCents)))}</strong> · 折合每天约 <strong class="sensitive">${esc(formatMoneyShort(baseCur, centsToText(dailyCents)))}</strong>`
      : "记一笔周期订阅后，这里会自动展示月均与未来 12 个月预计支出";

    const recordedLine = normRec.convertedCount > 0
      ? `已录金额 ${billCount} 笔（共 ${items.length} 份原件），历史录入合计 <span class="sensitive">${normRec.foreignConverted ? "≈ " : ""}${esc(formatMoneyShort(baseCur, centsToText(normRec.totalCents)))}</span>`
      : `共 ${items.length} 份原件`;

    const topRightPill = hasForeign
      ? `<button type="button" class="hero-norm-pill ${state.heroFxOpen ? "active" : ""}" data-toggle-hero-fx aria-expanded="${state.heroFxOpen ? "true" : "false"}">${ICO.fx} 折合 ${esc(baseCur)} · 参考汇率 ▾</button>`
      : `<button type="button" class="hero-norm-pill" data-open-fx title="切换主统计币种或查看离线汇率">${ICO.fx} 主币种 ${esc(baseCur)}</button>`;

    let breakdownHtml = "";
    if (hasForeign && state.heroFxOpen) {
      const subChips = rec.totals.map(([cur, m, y]) =>
        `<span class="hero-fx-chip sensitive">${esc(formatMoneyShort(cur, centsToText(m)))}/月<small>${esc(cur)} · 年 ${esc(formatMoneyShort(cur, centsToText(y)))}</small></span>`
      ).join("");
      const recChips = recorded.map((c) =>
        `<span class="hero-fx-chip sensitive">${esc(formatMoneyShort(c.currency, c.total_recorded))}<small>${esc(c.currency)} 历史已录</small></span>`
      ).join("");
      const skipNote = rec.skippedCurs.length ? `（未含暂不支持换算的 ${rec.skippedCurs.join(" / ")}）` : "";
      breakdownHtml = `
        <div class="hero-fx-breakdown">
          <div class="hero-fx-breakdown-head">
            <span>${esc(fxDisclosureCopy())}${esc(skipNote)}</span>
            <button type="button" class="fx-rate-btn" data-open-fx>${ICO.fx} 调整主币种 / 汇率</button>
          </div>
          ${subChips ? `<div class="hero-fx-breakdown-chips">${subChips}</div>` : ""}
          ${!subChips && recChips ? `<div class="hero-fx-breakdown-chips">${recChips}</div>` : ""}
        </div>
      `;
    }

    hero.innerHTML = `
      <div class="hero-primary">
        <div class="hero-top-bar">
          <span class="hero-eyebrow">订阅月均支出</span>
          ${topRightPill}
        </div>

        <div>
          ${primaryNumHtml}
          ${stepUpLineHtml}
        </div>

        ${breakdownHtml}

        <div class="hero-foot">
          <div class="hero-year">${yearLine}</div>
          <div class="hero-recorded">${recordedLine}</div>
        </div>
      </div>

      <div class="hero-signals">${signalCards.join("")}</div>
    `;

    runCountUps(hero);
    assignStagger(hero);
    bindFxQuickControls(hero);
    hero.querySelector("[data-toggle-hero-fx]")?.addEventListener("click", () => {
      state.heroFxOpen = !state.heroFxOpen;
      renderEditorialHero(ws);
    });

    hero.querySelectorAll("[data-sig-idx]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const r = rawRadar[Number(btn.getAttribute("data-sig-idx"))];
        if (!r) return;
        if (r.kind === "integrity_error") {
          navigateTo("security");
          return;
        }
        if (r.source_id) {
          const found = items.find((i) => i.source_id === r.source_id);
          if (found) { openDrawer(found); return; }
        }
        if (r.subscription_id) {
          const sub = state.subscriptionsById.get(r.subscription_id);
          const sid = sub?.latest_source_id || sub?.linked_source_ids?.[0];
          const found = sid ? items.find((i) => i.source_id === sid) : null;
          if (found) { openDrawer(found); return; }
        }
        state.collection = "reimbursable";
        renderAssetsPane(ws);
      });
    });
    hero.querySelectorAll("[data-sig-nav]").forEach((btn) => {
      btn.addEventListener("click", () => navigateTo(btn.getAttribute("data-sig-nav")));
    });
  }

  function renderAssetCard(item, isWide) {
    const ann = item.annotation || {};
    const amtVal = item.amount_fact ? item.amount_fact.value : null;
    const perVal = item.period_fact ? item.period_fact.value : null;
    const flags = item.status_flags || {};
    const kind = ann.asset_kind || "general";
    const kindMeta = ASSET_KIND_META[kind] || ASSET_KIND_META.general;
    const group = kind === "subscription" ? groupOfItem(item.source_id) : null;
    const sub = group?.sub || subscriptionOfItem(item);
    const title = sub?.vendor || ann.vendor || item.display_name;
    const subLine = sub?.plan_name || ann.plan_name || (ann.vendor ? item.display_name : item.media_type);
    const brand = brandStyleFor(title);
    const drift = item.price_drift || null;
    const prog = kind === "subscription" ? periodProgressInfo(perVal) : null;
    const renewal = group?.renewal || (kind === "subscription" ? nextRenewalInfo(item, sub) : null);
    const isInactiveSub = Boolean(sub && (sub.lifecycle_status === "cancelled" || sub.lifecycle_status === "paused"));

    let driftPill = "";
    if (drift) {
      const up = drift.direction === "up";
      driftPill = `<span class="micro-pill ${up ? "rose" : "green"}" title="较上期 ${esc(drift.prev_text)} 变动 ${esc(drift.diff_text)}">${up ? ICO.trendUp : ICO.trendDown} ${up ? `+${Math.abs(drift.pct_change)}%` : `-${Math.abs(drift.pct_change)}%`}</span>`;
    }

    let priceHtml = "";
    const targetCur = effectiveBaseCurrency(state.workspace);
    const curPhAmt = sub?.current_phase?.amount_text;
    const hasCurPhAmt = curPhAmt != null && String(curPhAmt).trim() !== "";
    const dispAmt = kind === "subscription" && hasCurPhAmt
      ? { currency: sub.current_phase.currency || sub.upcoming_currency || amtVal?.currency || "CNY", amount_text: String(curPhAmt) }
      : (kind === "subscription" && sub?.upcoming_amount_text && sub?.upcoming_currency)
        ? { currency: sub.upcoming_currency, amount_text: sub.upcoming_amount_text }
        : amtVal;

    if (dispAmt && dispAmt.amount_text != null && String(dispAmt.amount_text).trim() !== "") {
      const cyc = kind === "hardware"
        ? "一次购入"
        : kind === "license"
          ? "终身买断"
          : formatCycleLabel(sub?.billing_cycle || ann.billing_cycle, sub?.cadence_unit, sub?.cadence_count);
      const equiv = amountToCents(dispAmt.amount_text) > 0
        ? formatNormalizedEquiv(dispAmt.currency, dispAmt.amount_text, targetCur)
        : "";
      priceHtml = `
        <div class="oc-price-cluster">
          <div class="oc-amount sensitive">${renderEditorialMoney(dispAmt.currency, dispAmt.amount_text, !CURRENCY_SYMBOLS[dispAmt.currency])}</div>
          ${equiv ? `<span class="oc-equiv sensitive num" title="按本地参考汇率折算，原币种不变">${esc(equiv)}</span>` : ""}
          ${driftPill}
        </div>
        <span class="oc-cycle">${esc(cyc)}</span>
      `;
    } else if (flags.is_csv_statement) {
      priceHtml = `<span class="micro-pill slate">CSV 流水 · ${item.csv_row_count} 条</span><span class="oc-cycle">点击查看</span>`;
    } else if (flags.is_credit_or_order_warning) {
      priceHtml = `<span class="micro-pill amber">退款 / 未付订单</span><span class="oc-cycle">未计入</span>`;
    } else {
      priceHtml = `<span style="font-size:13px;font-weight:700;color:var(--amber)">缺少金额</span><span class="oc-cycle">点击补充</span>`;
    }

    let bodyHtml = "";
    if (kind === "hardware") {
      const w = warrantyInfo(ann.bill_date, ann.warranty_end);
      const cpd = amtVal ? costPerDayInfo(ann.bill_date, amtVal.currency, amtVal.amount_text) : null;
      const extraMeta = isWide
        ? `<div style="display:flex;gap:14px;flex-wrap:wrap;font-size:12px;color:var(--ink-3)">${ann.bill_date ? `<span>购入 ${esc(ann.bill_date)}</span>` : ""}${ann.warranty_end ? `<span>保修至 ${esc(ann.warranty_end)}</span>` : ""}${ann.notes ? `<span>${esc(ann.notes)}</span>` : ""}</div>`
        : "";
      if (w || cpd) {
        bodyHtml = `
          <div class="hw-instrument">
            <div>
              ${cpd ? `<div class="hw-cpd-num sensitive">${esc(cpd.perDayText)} <span style="font-size:11.5px;font-weight:500;color:var(--ink-3)">/ 天</span></div><div class="hw-cpd-sub">已用 ${cpd.daysUsed} 天${w ? ` · ${esc(w.statusLabel)}` : ""}</div>` : `<div class="hw-cpd-sub">${esc(w.statusLabel)}</div>`}
            </div>
            ${w ? renderRingGauge(w.remPct, w.color, w.shortTag) : ""}
          </div>
          ${extraMeta}
        `;
      } else {
        bodyHtml = extraMeta;
      }
    } else if (kind === "license") {
      const parts = [];
      if (ann.license_scope) parts.push(`<div style="font-size:12px;color:var(--ink-2)">${esc(ann.license_scope)}${isWide && ann.bill_date ? ` · 购于 ${esc(ann.bill_date)}` : ""}</div>`);
      if (ann.license_key) {
        parts.push(`
          <div class="serial-plate">
            <span class="sensitive">${esc(maskLicenseKey(ann.license_key))}</span>
            <button type="button" class="copy-key-pill" data-copy-key-sid="${esc(item.source_id)}">${ICO.copy} 复制密钥</button>
          </div>
        `);
      }
      if (isWide && ann.notes) parts.push(`<div style="font-size:12px;color:var(--ink-3)">${esc(ann.notes)}</div>`);
      bodyHtml = parts.join("");
    } else if (kind === "subscription") {
      const subBadges = [];
      if (sub) {
        const st = sub.lifecycle_status || "active";
        if (st !== "active" && LIFECYCLE_META[st]) {
          const stTxt = st === "cancel_at_period_end" && sub.cancel_effective_date
            ? `已取消 · 可用至 ${sub.cancel_effective_date.slice(5).replace("-", "/")}`
            : LIFECYCLE_META[st].label;
          subBadges.push(`<span class="micro-pill ${LIFECYCLE_META[st].pill}">${esc(stTxt)}</span>`);
        }
        if (sub.auto_renew === false && st === "active") {
          subBadges.push(`<span class="micro-pill slate">到期不续</span>`);
        }
        const curPh = sub.current_phase;
        const nxtPh = sub.next_phase;
        if (curPh && (curPh.phase_kind === "promo" || curPh.phase_kind === "trial") && nxtPh && !isInactiveSub) {
          const trans = sub.phase_transition_date ? sub.phase_transition_date.slice(5).replace("-", "/") : "";
          const remPart = curPh.remaining_cycles != null && curPh.remaining_cycles > 0
            ? (curPh.phase_kind === "trial" ? `试用中` : `优惠剩 ${curPh.remaining_cycles} 期`)
            : (curPh.phase_kind === "trial" ? "试用中" : "优惠期");
          const nxtTxt = formatMoneyShort(nxtPh.currency || curPh.currency, nxtPh.amount_text);
          const verb = curPh.phase_kind === "trial" ? "转正" : "涨至";
          subBadges.push(`<span class="micro-pill amber sensitive">${esc(remPart)}${trans ? ` · ${esc(trans)}` : ""} ${verb} ${esc(nxtTxt)}</span>`);
        }
        if (typeof sub.personal_share_ratio === "number" && sub.personal_share_ratio > 0 && sub.personal_share_ratio < 0.999) {
          subBadges.push(`<span class="micro-pill iris">个人分摊 ${Math.round(sub.personal_share_ratio * 100)}%</span>`);
        }
      }

      let meterHtml = "";
      if (renewal?.inactive) {
        const stLbl = LIFECYCLE_META[renewal.status]?.label || "已停用";
        meterHtml = `<div class="meter-caption"><span>${esc(stLbl)}${renewal.cancelDate ? ` · 截至 ${esc(renewal.cancelDate)}` : ""}</span><span>不计入月均</span></div>`;
      } else if (renewal && !renewal.stale) {
        const lead = renewal.status === "cancel_at_period_end"
          ? `可用至 ${renewal.date.slice(5).replace("-", "/")}`
          : renewal.autoRenew === false
            ? `本期至 ${renewal.date.slice(5).replace("-", "/")}`
            : `下次扣费 · ${renewal.date.slice(5).replace("-", "/")}`;
        meterHtml = `
          <div>
            <div class="meter-caption"><span>${esc(lead)}</span><span>${esc(relDayLabel(renewal.daysLeft))}</span></div>
            ${renderTickMeter(renewal.pct, renewal.status === "cancel_at_period_end")}
          </div>
        `;
      } else if (renewal?.stale) {
        meterHtml = `
          <div>
            <div class="meter-caption"><span>最近账单期至 ${esc(renewal.last)}</span><span>未录新账单（待核实）</span></div>
            ${renderTickMeter(100, true)}
          </div>
        `;
      } else if (prog) {
        meterHtml = `
          <div>
            <div class="meter-caption"><span>${esc(prog.range)}</span><span>${esc(prog.statusLabel)}</span></div>
            ${renderTickMeter(prog.pct, prog.periodEnded)}
          </div>
        `;
      } else if (ann.bill_date) {
        meterHtml = `<div style="font-size:12px;color:var(--ink-3)">账单日 ${esc(ann.bill_date)}</div>`;
      }
      const noteText = String(sub?.notes || ann.notes || "").trim();
      bodyHtml = `
        ${subBadges.length ? `<div class="oc-badges-row">${subBadges.join("")}</div>` : ""}
        ${meterHtml}
        ${noteText ? `<div class="oc-note" title="${esc(noteText)}">${esc(noteText)}</div>` : ""}
      `;
    } else if (kind === "reimbursable") {
      bodyHtml = `
        ${ann.bill_date ? `<div style="font-size:12px;color:var(--ink-3)">开票日期 ${esc(ann.bill_date)}${ann.notes ? ` · ${esc(ann.notes.slice(0, 26))}` : ""}</div>` : ""}
        <div class="ticket-divider"></div>
      `;
    } else if (ann.bill_date) {
      bodyHtml = `<div style="font-size:12px;color:var(--ink-3)">日期 ${esc(ann.bill_date)}</div>`;
    }

    const reimbStatus = ann.reimburse_status && ann.reimburse_status !== "none"
      ? ann.reimburse_status
      : kind === "reimbursable" ? "pending" : null;
    const stampHtml = reimbStatus && REIMBURSE_META[reimbStatus]
      ? `<button type="button" class="stamp-btn ${REIMBURSE_META[reimbStatus].cls}" data-reimb-sid="${esc(item.source_id)}" data-reimb-cur="${esc(reimbStatus)}" title="点击切换报销进度">${REIMBURSE_META[reimbStatus].label} ${ICO.refresh}</button>`
      : "";

    const metaStr = [sub?.account_label || ann.account_label, sub?.category || ann.category, flags.has_duplicate ? `防重 ×${item.occurrence_count}` : ""].filter(Boolean).join(" · ") || "未分组";
    const spineHtml = kind === "subscription" ? `<span class="obj-spine" style="background:${brand.bg}"></span>` : "";
    const hasConflict = getConflictFlags(item).hasAnyConflict;
    const showKindPill = hasConflict || state.collection === "all";
    const kindPillHtml = showKindPill
      ? `<span class="micro-pill ${hasConflict ? "amber" : kindMeta.pill}">${hasConflict ? "待确认冲突" : esc(kindMeta.label)}</span>`
      : "";
    const integrityHtml = item.object_intact === false ? `<span class="micro-pill rose" title="原件校验异常">校验异常</span>` : "";
    const billCountHtml = group && group.items.length > 1 ? `<span class="bill-count" title="同一个订阅的账单，点开卡片可以逐张查看">${group.items.length} 张账单</span>` : "";

    return `
      <article class="obj-card kind-${esc(kind)} ${isInactiveSub ? "is-inactive" : ""}" tabindex="0" role="button" data-source-id="${esc(item.source_id)}">
        ${spineHtml}
        <div class="oc-top">
          <div class="oc-id">
            <div class="brand-badge" style="background:${brand.bg}">${esc(brand.mark)}</div>
            <div style="min-width:0">
              <div class="oc-title">${esc(title)}</div>
              <div class="oc-sub">${esc(subLine)}</div>
            </div>
          </div>
          ${kindPillHtml}
        </div>

        <div class="oc-price-row">${priceHtml}</div>
        ${bodyHtml}

        <div class="oc-foot ${kind === "reimbursable" ? "" : "ruled"}">
          <span class="sensitive" style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap">${esc(metaStr)}</span>
          <span class="oc-foot-right">${billCountHtml}${stampHtml || integrityHtml}</span>
        </div>
      </article>
    `;
  }

  function renderFilingStripRow(item) {
    const ann = item.annotation || {};
    const amtVal = item.amount_fact ? item.amount_fact.value : null;
    const perVal = item.period_fact ? item.period_fact.value : null;
    const flags = item.status_flags || {};
    const title = ann.vendor || item.display_name;
    const brand = brandStyleFor(title);

    const targetCur = effectiveFxTarget(state.workspace);
    const conflicts = getConflictFlags(item);
    const reasonText = describeExtractionReason(item);
    let meta = "";
    let rightHtml = "";
    if (flags.is_csv_statement) {
      meta = `${item.display_name} · ${item.csv_row_count || 0} 条流水${ann.account_label ? ` · ${ann.account_label}` : ""}`;
      rightHtml = `<span class="micro-pill slate">CSV 流水</span><button type="button" class="btn btn-soft btn-sm" data-open-csv-view="1">查看流水</button>`;
    } else if (flags.needs_manual_entry || conflicts.hasAnyConflict) {
      const conflictHint = conflicts.hasPeriodConflict && !conflicts.hasAmountConflict
        ? "检测到多个候选服务周期待确认"
        : conflicts.hasAmountConflict ? "检测到多个候选金额待确认" : "尚未记录金额";
      meta = `${item.media_type} · ${formatBytes(item.byte_length)} · ${reasonText || conflictHint}`;
      rightHtml = `<span class="micro-pill amber">${conflicts.hasAnyConflict ? "待确认" : "缺少金额"}</span><button type="button" class="btn btn-soft btn-sm" data-open-triage="1">去补充</button>`;
    } else {
      const range = perVal?.period_start ? `${perVal.period_start} — ${perVal.period_end}` : ann.bill_date || "";
      meta = [ann.plan_name, range, ann.account_label].filter(Boolean).join(" · ");
      const driftBadge = item.price_drift
        ? `<span class="micro-pill ${item.price_drift.direction === "up" ? "rose" : "green"}">${item.price_drift.direction === "up" ? `+${Math.abs(item.price_drift.pct_change)}%` : `-${Math.abs(item.price_drift.pct_change)}%`}</span>`
        : "";
      const equiv = amtVal?.amount_text ? formatNormalizedEquiv(amtVal.currency, amtVal.amount_text, targetCur) : "";
      rightHtml = `${driftBadge}${amtVal?.amount_text ? `<strong class="sensitive num" style="font-size:13.5px">${esc(formatMoney(amtVal.currency, amtVal.amount_text))}</strong>` : ""}${equiv ? `<span class="oc-equiv sensitive num">${esc(equiv)}</span>` : ""}<span class="micro-pill slate">往期</span>`;
    }

    return `
      <div class="filing-strip" tabindex="0" role="button" data-source-id="${esc(item.source_id)}">
        <div class="filing-left">
          <div class="brand-badge brand-badge-sm" style="background:${brand.bg}">${esc(brand.mark)}</div>
          <div style="min-width:0">
            <div class="filing-title">${esc(title)}</div>
            <div class="filing-meta sensitive">${esc(meta)}</div>
          </div>
        </div>
        <div class="filing-right">${rightHtml}</div>
      </div>
    `;
  }

  function renderObjectGallery(list, stage) {
    const isWide = state.collection === "hardware" || state.collection === "license";
    // 同一个订阅的多张账单只显示最新一张；搜到旧账单时也换成它所属订阅的最新卡片
    const seen = new Set();
    list = list.map((it) => {
      const g = it.annotation?.asset_kind === "subscription" ? groupOfItem(it.source_id) : null;
      return g ? g.latest : it;
    }).filter((it) => (seen.has(it.source_id) ? false : seen.add(it.source_id)));
    if (state.sortOrder === "renewal_asc") {
      list.sort((a, b) => renewalSortScore(a) - renewalSortScore(b));
    } else if (state.sortOrder === "amount_desc") {
      const targetCur = effectiveBaseCurrency(state.workspace);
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
    let mainItems = list;
    let secondaryItems = [];
    let secondaryLabel = "";

    if (state.collection === "all") {
      mainItems = [];
      secondaryItems = [];
      for (const it of list) {
        const f = it.status_flags || {};
        if (f.is_csv_statement || f.needs_manual_entry || isActiveCreditWarning(it)) {
          secondaryItems.push(it);
        } else {
          mainItems.push(it);
        }
      }
      secondaryLabel = "流水与待处理文件";
    }

    const gridClass = isWide
      ? (mainItems.length === 1 ? "wide-grid solo-grid" : "wide-grid")
      : "";
    const primaryHtml = mainItems.length
      ? `<div class="object-gallery ${gridClass}">${mainItems.map((it) => renderAssetCard(it, isWide)).join("")}</div>`
      : "";

    if (secondaryItems.length === 0) {
      state.secondaryBatchMode = false;
      state.secondarySelectedIds.clear();
      state.secondaryBatchConfirm = false;
      state.secondaryLastCheckedIdx = -1;
    } else if (state.secondaryBatchMode) {
      const validSec = new Set(secondaryItems.map((i) => i.source_id));
      for (const id of [...state.secondarySelectedIds]) {
        if (!validSec.has(id)) state.secondarySelectedIds.delete(id);
      }
      if (state.secondarySelectedIds.size === 0) state.secondaryBatchConfirm = false;
    }

    const renderSecondaryBatchRow = (item, idx) => {
      const ann = item.annotation || {};
      const flags = item.status_flags || {};
      const conflicts = getConflictFlags(item);
      const title = ann.vendor || item.display_name;
      const brand = brandStyleFor(title);
      const reasonText = describeExtractionReason(item);
      let meta = "";
      let badgeHtml = "";
      if (flags.is_csv_statement) {
        meta = `${item.display_name} · ${item.csv_row_count || 0} 条流水`;
        badgeHtml = `<span class="micro-pill slate">CSV 流水</span>`;
      } else if (isActiveCreditWarning(item)) {
        meta = `${item.display_name} · ${formatBytes(item.byte_length)}`;
        badgeHtml = `<span class="micro-pill amber">退款 / 未付</span>`;
      } else {
        meta = `${item.display_name} · ${formatBytes(item.byte_length)}${reasonText ? ` · ${reasonText}` : ""}`;
        badgeHtml = `<span class="micro-pill amber">${conflicts.hasAnyConflict ? "待确认" : "缺少金额"}</span>`;
      }
      const checked = state.secondarySelectedIds.has(item.source_id);
      return `
        <div class="filing-strip ${checked ? "batch-selected" : ""}" data-sec-batch-sid="${esc(item.source_id)}" data-sec-batch-idx="${idx}" role="checkbox" aria-checked="${checked ? "true" : "false"}" tabindex="0">
          <div class="filing-left">
            <input type="checkbox" class="batch-check" data-sec-chk="${esc(item.source_id)}" ${checked ? "checked" : ""} aria-label="选择 ${esc(title)}">
            <div class="brand-badge brand-badge-sm" style="background:${brand.bg}">${esc(brand.mark)}</div>
            <div style="min-width:0">
              <div class="filing-title">${esc(title)}</div>
              <div class="filing-meta sensitive">${esc(meta)}</div>
            </div>
          </div>
          <div class="filing-right">
            ${badgeHtml}
            <button type="button" class="btn btn-ghost btn-xs" data-sec-preview-sid="${esc(item.source_id)}">查看</button>
          </div>
        </div>
      `;
    };

    const secSelCount = state.secondarySelectedIds.size;
    const secNonBill = secondaryItems.filter((it) => it.non_bill_likely);
    const secAllSelected = secondaryItems.length > 0 && secSelCount === secondaryItems.length;
    const secondaryHeadActions = state.secondaryBatchMode
      ? `
        <div class="stage-batch-bar">
          <span style="font-size:12px;color:var(--ink-3)">已选 <strong>${secSelCount}</strong> / ${secondaryItems.length} 项</span>
          ${secNonBill.length > 0 ? `<button type="button" id="btn-sec-sel-nonbill" class="btn btn-soft btn-xs">勾选疑似非账单 (${secNonBill.length})</button>` : ""}
          <button type="button" id="btn-sec-toggle-all" class="btn btn-ghost btn-xs">${secAllSelected ? "取消全选" : "全选"}</button>
          <button type="button" id="btn-sec-ask-delete" class="btn btn-rose btn-xs" ${secSelCount === 0 ? "disabled" : ""}>删除已选 (${secSelCount})</button>
          <button type="button" id="btn-sec-exit-batch" class="btn btn-soft btn-xs">完成</button>
        </div>
      `
      : `<button type="button" id="btn-sec-enter-batch" class="btn btn-ghost btn-xs">批量清理</button>`;

    const secondaryConfirmHtml = state.secondaryBatchMode && state.secondaryBatchConfirm && secSelCount > 0
      ? `
        <div class="delete-confirm stage-batch-confirm">
          <span>确定永久删除已选的 ${secSelCount} 份记录和对应的加密原件吗？此操作不可撤销。</span>
          <div class="btn-row">
            <button type="button" id="btn-sec-cancel-delete" class="btn btn-ghost btn-sm">取消</button>
            <button type="button" id="btn-sec-confirm-delete" class="btn btn-rose btn-sm">确认删除 ${secSelCount} 份</button>
          </div>
        </div>
      `
      : "";

    const secondaryHtml = secondaryItems.length
      ? `
        <div class="stage-section" ${mainItems.length === 0 ? 'style="margin-top:0"' : ""}>
          <div class="stage-section-head">
            <span class="stage-section-title">${esc(secondaryLabel)} <span class="micro-pill slate">${secondaryItems.length}</span></span>
            ${secondaryHeadActions}
          </div>
          ${secondaryConfirmHtml}
          <div class="filing-list">${state.secondaryBatchMode ? secondaryItems.map(renderSecondaryBatchRow).join("") : secondaryItems.map(renderFilingStripRow).join("")}</div>
        </div>
      `
      : "";

    stage.innerHTML = `${primaryHtml}${secondaryHtml}`;
    bindStageActions(stage);

    if (secondaryItems.length > 0) {
      $("btn-sec-enter-batch")?.addEventListener("click", () => {
        state.secondaryBatchMode = true;
        state.secondarySelectedIds.clear();
        state.secondaryBatchConfirm = false;
        state.secondaryLastCheckedIdx = -1;
        renderAssetsPane(state.workspace);
      });
      $("btn-sec-exit-batch")?.addEventListener("click", () => {
        state.secondaryBatchMode = false;
        state.secondarySelectedIds.clear();
        state.secondaryBatchConfirm = false;
        state.secondaryLastCheckedIdx = -1;
        renderAssetsPane(state.workspace);
      });
      $("btn-sec-sel-nonbill")?.addEventListener("click", () => {
        secNonBill.forEach((it) => state.secondarySelectedIds.add(it.source_id));
        state.secondaryBatchConfirm = false;
        renderAssetsPane(state.workspace);
      });
      $("btn-sec-toggle-all")?.addEventListener("click", () => {
        if (secAllSelected) {
          state.secondarySelectedIds.clear();
        } else {
          secondaryItems.forEach((it) => state.secondarySelectedIds.add(it.source_id));
        }
        state.secondaryBatchConfirm = false;
        renderAssetsPane(state.workspace);
      });
      $("btn-sec-ask-delete")?.addEventListener("click", () => {
        if (state.secondarySelectedIds.size === 0) return;
        state.secondaryBatchConfirm = true;
        renderAssetsPane(state.workspace);
      });
      $("btn-sec-cancel-delete")?.addEventListener("click", () => {
        state.secondaryBatchConfirm = false;
        renderAssetsPane(state.workspace);
      });
      $("btn-sec-confirm-delete")?.addEventListener("click", async () => {
        const ids = [...state.secondarySelectedIds];
        if (!ids.length) return;
        const btn = $("btn-sec-confirm-delete");
        btn.disabled = true; btn.textContent = "删除中…";
        try {
          await deleteSourcesBatch(ids);
        } catch (err) {
          showToast(err.message || "批量删除失败", "error");
          btn.disabled = false; btn.textContent = `确认删除 ${ids.length} 份`;
        }
      });
      if (state.secondaryBatchMode) {
        const toggleSecRow = (sid, idx, shiftKey) => {
          const wantChecked = !state.secondarySelectedIds.has(sid);
          if (shiftKey && state.secondaryLastCheckedIdx >= 0 && state.secondaryLastCheckedIdx < secondaryItems.length) {
            const [lo, hi] = [Math.min(state.secondaryLastCheckedIdx, idx), Math.max(state.secondaryLastCheckedIdx, idx)];
            for (let k = lo; k <= hi; k += 1) {
              if (wantChecked) state.secondarySelectedIds.add(secondaryItems[k].source_id);
              else state.secondarySelectedIds.delete(secondaryItems[k].source_id);
            }
          } else {
            if (wantChecked) state.secondarySelectedIds.add(sid);
            else state.secondarySelectedIds.delete(sid);
          }
          state.secondaryLastCheckedIdx = idx;
          state.secondaryBatchConfirm = false;
          renderAssetsPane(state.workspace);
        };
        stage.querySelectorAll("[data-sec-preview-sid]").forEach((btn) => {
          btn.addEventListener("click", (e) => {
            e.stopPropagation();
            const found = (state.workspace.items || []).find((i) => i.source_id === btn.getAttribute("data-sec-preview-sid"));
            if (found) openDrawer(found);
          });
        });
        stage.querySelectorAll("[data-sec-batch-sid]").forEach((row) => {
          const sid = row.getAttribute("data-sec-batch-sid");
          const idx = Number(row.getAttribute("data-sec-batch-idx"));
          row.addEventListener("click", (e) => {
            if (e.target.closest("[data-sec-preview-sid]")) return;
            toggleSecRow(sid, idx, e.shiftKey);
          });
          row.addEventListener("keydown", (e) => {
            if ((e.key === " " || e.key === "Enter") && e.target === row) {
              e.preventDefault();
              toggleSecRow(sid, idx, e.shiftKey);
            }
          });
        });
      }
    }
  }

