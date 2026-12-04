  function csvRowDirectionMeta(r) {
    const dir = String(r?.direction || "").trim().toLowerCase();
    const st = String(r?.status || "").trim().toLowerCase();
    const looksClosed = ["closed", "failed", "cancelled", "canceled", "void"].includes(dir)
      || (dir === "refund" && /关闭|失败|取消|作废|closed|failed|cancel|void/.test(st));
    if (looksClosed) return { nonExpense: true, label: "交易关闭", pill: "slate" };
    if (dir === "refund") return { nonExpense: true, label: "退款", pill: "amber" };
    if (dir === "income") return { nonExpense: true, label: "收入", pill: "green" };
    if (dir === "neutral") return { nonExpense: true, label: "中性交易", pill: "slate" };
    return { nonExpense: false, label: "", pill: "slate" };
  }

  function extractCsvProvenance(it) {
    if (it?.csv_provenance && it.csv_provenance.parent_source_id) {
      return {
        parent_source_id: String(it.csv_provenance.parent_source_id),
        row_number: it.csv_provenance.row_number != null ? Number(it.csv_provenance.row_number) : null,
      };
    }
    const notes = String(it?.annotation?.notes || "");
    const m = notes.match(/源自\s*CSV\s*流水第\s*(\d+)\s*行[（(]([^）)]+)[）)]/);
    if (m) return { parent_source_id: m[2].trim(), row_number: Number(m[1]) };
    return null;
  }

  function findCsvMatch(r, allVaultItems, parentSourceId, fallbackCurrency) {
    const rowNo = r.row_number != null ? Number(r.row_number) : null;
    if (parentSourceId && rowNo !== null) {
      const exact = (allVaultItems || []).find((it) => {
        if (it.status_flags?.is_csv_statement) return false;
        const prov = extractCsvProvenance(it);
        return prov && prov.parent_source_id === parentSourceId && prov.row_number === rowNo;
      });
      if (exact) return { kind: "exact", item: exact };
    }
    const rDate = String(r.date || "").slice(0, 10);
    const rMerch = String(r.merchant || "").trim().toLowerCase();
    const rAmt = String(r.amount_text || "").trim();
    const rCur = String(r.currency || fallbackCurrency || "").trim().toUpperCase();
    if (!rMerch || !rDate || !rAmt || !rCur) return null;
    const fuzzy = (allVaultItems || []).find((it) => {
      if (it.status_flags?.is_csv_statement) return false;
      const a = it.annotation || {};
      const v = it.amount_fact?.value;
      if (!v || v.currency !== rCur || v.amount_text !== rAmt) return false;
      const sameVendor = (a.vendor || "").trim().toLowerCase() === rMerch;
      const sameDate = (a.bill_date || "").slice(0, 10) === rDate;
      return sameVendor && sameDate;
    });
    return fuzzy ? { kind: "fuzzy", item: fuzzy } : null;
  }

  function formatCsvAmountHtml(r, fallbackCur) {
    const rawCur = String(r.currency || "").trim().toUpperCase();
    const amt = String(r.amount_text || "").trim();
    if (!amt) return "—";
    if (rawCur) return esc(formatMoney(rawCur, amt));
    if (fallbackCur) {
      return `${esc(formatMoney(fallbackCur, amt))}<span class="csv-unmarked" title="原流水未标注币种，按所选默认币种展示与加入">默认</span>`;
    }
    const [whole, frac] = amt.split(".");
    const numStr = `${formatWithCommas(whole || "0")}${frac !== undefined ? `.${frac}` : ""}`;
    return `${esc(numStr)}<span class="csv-unmarked">未标注币种</span>`;
  }

  function csvTruncationText(item, rowCount) {
    const meta = item?.extraction_meta || {};
    if (!meta.truncated) return "";
    const total = meta.total_rows || meta.total_count;
    return total
      ? `提示：原流水文件共 ${total} 条记录，当前已展示前 ${rowCount} 条，其余记录未在表格展开（原件已完整存证）。`
      : `提示：原流水文件行数超过单次展示上限，当前已展示前 ${rowCount} 条（原件已完整存证）。`;
  }

  function renderCsvCurrencyOptionsHtml(selectedVal) {
    const curs = state.bootstrap?.currencies || FX_CURRENCIES;
    return `<option value="" ${!selectedVal ? "selected" : ""}>默认币种：未选择</option>` +
      curs.map((c) => `<option value="${esc(c)}" ${selectedVal === c ? "selected" : ""}>默认：${esc(c)} ${esc(CURRENCY_SYMBOLS[c] || "")}</option>`).join("");
  }

  function renderCsvWorkspace(list, stage) {
    const cardsHtml = list.map((item, cIdx) => {
      const ann = item.annotation || {};
      const title = ann.vendor || item.display_name;
      const brand = brandStyleFor(title);
      const rows = (item.candidates || [])
        .filter((c) => c.kind === "csv_transaction")
        .map((c) => ({ ...c.value, raw_line: c.excerpt }));
      const hasUnmarked = rows.some((r) => !String(r.currency || "").trim());
      const truncMsg = csvTruncationText(item, rows.length);
      const prevUi = state.csvUiState.get(item.source_id);
      const defCur = prevUi?.defaultCurrency || "";

      return `
        <section class="csv-ws-card" data-csv-card="${cIdx}" data-csv-sid="${esc(item.source_id)}">
          <div class="csv-ws-head">
            <div class="csv-ws-id">
              <div class="brand-badge brand-badge-sm" style="background:${brand.bg}">${esc(brand.mark)}</div>
              <div style="min-width:0">
                <div style="font-size:14.5px;font-weight:700">${esc(title)}</div>
                <div style="font-size:12px;color:var(--ink-3)" class="sensitive">${esc(item.display_name)} · 共 ${rows.length} 条${ann.account_label ? ` · ${esc(ann.account_label)}` : ""}${hasUnmarked ? " · 含未标注币种记录" : ""}</div>
              </div>
            </div>
            <div class="csv-ws-tools">
              ${hasUnmarked || defCur ? `<select class="ghost-select" data-csv-default-cur="${cIdx}" title="为未标注币种的流水行指定加入账本时的默认币种" aria-label="未标注币种流水的默认币种">${renderCsvCurrencyOptionsHtml(defCur)}</select>` : ""}
              <div class="search-capsule" style="width:200px">
                <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><circle cx="11" cy="11" r="7"/><path d="m20 20-3.5-3.5"/></svg>
                <input type="search" data-csv-filter-q="${cIdx}" placeholder="筛选商户、说明或分类…">
              </div>
              <label class="check-row compact">
                <input type="checkbox" data-csv-filter-exp="${cIdx}" checked>
                <span>仅看支出</span>
              </label>
              <button type="button" class="btn btn-soft btn-sm" data-csv-open-detail="${esc(item.source_id)}">原件与详情</button>
            </div>
          </div>
          ${truncMsg ? `<div class="csv-trunc-banner">${esc(truncMsg)}</div>` : ""}
          <div style="overflow-x:auto">
            <table class="csv-ws-table">
              <thead>
                <tr>
                  <th>日期</th>
                  <th>商户</th>
                  <th>商品说明与分类</th>
                  <th class="right">金额</th>
                  <th class="right">操作</th>
                </tr>
              </thead>
              <tbody data-csv-tbody="${cIdx}"></tbody>
            </table>
          </div>
          <div class="csv-ws-foot" data-csv-foot="${cIdx}"></div>
        </section>
      `;
    }).join("");

    stage.innerHTML = `<div class="csv-workspace-stack">${cardsHtml}</div>`;

    const allVaultItems = state.workspace?.items || [];

    list.forEach((item, cIdx) => {
      const allRows = (item.candidates || [])
        .filter((c) => c.kind === "csv_transaction")
        .map((c) => ({ ...c.value, raw_line: c.excerpt }));
      const tbody = stage.querySelector(`[data-csv-tbody="${cIdx}"]`);
      const foot = stage.querySelector(`[data-csv-foot="${cIdx}"]`);
      const qInput = stage.querySelector(`[data-csv-filter-q="${cIdx}"]`);
      const expChk = stage.querySelector(`[data-csv-filter-exp="${cIdx}"]`);
      const defCurSel = stage.querySelector(`[data-csv-default-cur="${cIdx}"]`);
      const uiState = state.csvUiState.get(item.source_id) || { q: "", expOnly: true, limit: 100, defaultCurrency: "" };
      state.csvUiState.set(item.source_id, uiState);
      qInput.value = uiState.q;
      expChk.checked = uiState.expOnly;
      if (defCurSel) defCurSel.value = uiState.defaultCurrency || "";

      const paintRows = () => {
        uiState.q = qInput.value || "";
        uiState.expOnly = expChk.checked;
        if (defCurSel) uiState.defaultCurrency = defCurSel.value || "";
        const q = uiState.q.trim().toLowerCase();
        const expOnly = uiState.expOnly;
        const filtered = allRows.filter((r) => {
          const dMeta = csvRowDirectionMeta(r);
          if (expOnly && dMeta.nonExpense) return false;
          if (q && !`${r.merchant || ""} ${r.description || ""} ${r.category || ""} ${r.payment_method || ""} ${r.status || ""} ${r.date || ""} ${r.amount_text || ""}`.toLowerCase().includes(q)) return false;
          return true;
        });

        const sums = {};
        let unmarkedCents = 0;
        for (const r of filtered) {
          const c = String(r.currency || "").trim().toUpperCase() || uiState.defaultCurrency || "";
          const cents = amountToCents(r.amount_text);
          if (c) sums[c] = (sums[c] || 0) + cents;
          else unmarkedCents += cents;
        }
        const sumParts = Object.entries(sums).map(([c, v]) => formatMoney(c, centsToText(v)));
        if (unmarkedCents > 0) sumParts.push(`未标注币种 ${formatWithCommas(centsToText(unmarkedCents))}`);
        const sumText = sumParts.join(" · ") || "—";
        const shownCount = Math.min(filtered.length, uiState.limit);
        const moreBtn = filtered.length > shownCount
          ? ` <button type="button" class="btn btn-soft btn-sm" data-csv-more="${cIdx}" style="margin-left:8px">加载更多（剩余 ${filtered.length - shownCount} 条）</button>`
          : "";
        foot.innerHTML = `<span>当前显示 <strong>${shownCount}</strong> / ${filtered.length} 条${expOnly ? "支出" : "记录"}${moreBtn}</span><span>合计 <strong class="sensitive">${esc(sumText)}</strong></span>`;
        const moreEl = foot.querySelector(`[data-csv-more="${cIdx}"]`);
        if (moreEl) {
          moreEl.addEventListener("click", () => {
            uiState.limit += 150;
            paintRows();
          });
        }

        if (!filtered.length) {
          tbody.innerHTML = `<tr><td colspan="5" style="text-align:center;color:var(--ink-3);padding:24px">没有符合条件的流水记录</td></tr>`;
          return;
        }
        tbody.innerHTML = filtered.slice(0, uiState.limit).map((r, rIdx) => {
          const match = findCsvMatch(r, allVaultItems, item.source_id, uiState.defaultCurrency);
          const dMeta = csvRowDirectionMeta(r);
          let actBtn = "";
          if (match && match.kind === "exact") {
            actBtn = `<button type="button" class="csv-added-btn" data-ws-open-existing="${esc(match.item.source_id)}">${ICO.check} 已在账本</button>`;
          } else if (dMeta.nonExpense) {
            actBtn = `<span class="micro-pill ${dMeta.pill}">${esc(dMeta.label)} · 不计支出</span>`;
          } else {
            const softHint = match && match.kind === "fuzzy"
              ? `<button type="button" class="csv-soft-link" data-ws-open-existing="${esc(match.item.source_id)}" title="账本中已有同日同商户同金额记录，点击核对">疑似已有</button>`
              : "";
            actBtn = `<span class="csv-soft-row">${softHint}<button type="button" class="btn btn-soft btn-sm" data-ws-promote="${rIdx}">加入账本</button></span>`;
          }
          const metaTags = [];
          if (r.category) metaTags.push(`<span class="micro-pill slate">${esc(r.category)}</span>`);
          if (r.payment_method) metaTags.push(`<span>${esc(r.payment_method)}</span>`);
          if (r.status) metaTags.push(`<span>${esc(r.status)}</span>`);
          return `
            <tr>
              <td style="font-size:12px;color:var(--ink-3);white-space:nowrap" class="num">${esc(r.date || "—")}</td>
              <td style="font-weight:600">${esc(r.merchant || "未标注商户")}</td>
              <td style="color:var(--ink-2)">
                <div>${esc(r.description || "—")}</div>
                ${metaTags.length ? `<div class="csv-meta-tags">${metaTags.join("")}</div>` : ""}
              </td>
              <td class="right sensitive num" style="font-weight:700;white-space:nowrap">${formatCsvAmountHtml(r, uiState.defaultCurrency)}</td>
              <td class="right">${actBtn}</td>
            </tr>
          `;
        }).join("");

        tbody.querySelectorAll("[data-ws-open-existing]").forEach((btn) => {
          btn.addEventListener("click", () => {
            const found = allVaultItems.find((i) => i.source_id === btn.getAttribute("data-ws-open-existing"));
            if (found) openDrawer(found);
          });
        });

        tbody.querySelectorAll("[data-ws-promote]").forEach((btn) => {
          btn.addEventListener("click", async () => {
            const r = filtered[Number(btn.getAttribute("data-ws-promote"))];
            if (!r) return;
            const effectiveCur = String(r.currency || "").trim().toUpperCase() || uiState.defaultCurrency || "";
            if (!effectiveCur) {
              showToast("该流水未标注币种，请先在上方选择默认币种后再加入账本", "error");
              if (defCurSel) defCurSel.focus();
              return;
            }
            btn.disabled = true;
            btn.textContent = "加入中…";
            try {
              const res = await api("POST", "/api/csv/promote", {
                parent_source_id: item.source_id,
                row_number: r.row_number,
                merchant: r.merchant || "",
                description: r.description || "",
                date: r.date || "",
                currency: effectiveCur,
                amount_text: r.amount_text || "",
                direction: r.direction || "",
                billing_cycle: "unknown",
                category: r.category || undefined,
                account_label: r.account_hint || undefined,
                raw_line: r.raw_line || "",
              });
              showToast(res.storage_reused ? "这条流水已经加过，已跳过重复" : `已将「${r.merchant || "该笔流水"}」加入账本`, "ok");
              await refreshWorkspace();
            } catch (err) {
              showToast(err.message, "error");
              btn.disabled = false;
              btn.textContent = "加入账本";
            }
          });
        });
      };

      qInput.addEventListener("input", () => { uiState.limit = 100; paintRows(); });
      expChk.addEventListener("change", () => { uiState.limit = 100; paintRows(); });
      if (defCurSel) defCurSel.addEventListener("change", () => { uiState.defaultCurrency = defCurSel.value || ""; paintRows(); });
      paintRows();
    });

    stage.querySelectorAll("[data-csv-open-detail]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const found = (state.workspace.items || []).find((i) => i.source_id === btn.getAttribute("data-csv-open-detail"));
        if (found) openDrawer(found, "evidence");
      });
    });
  }

  function renderTableView(list, stage) {
    const targetCur = effectiveFxTarget(state.workspace);
    const rows = list.map((item) => {
      const ann = item.annotation || {};
      const amtVal = item.amount_fact ? item.amount_fact.value : null;
      const perVal = item.period_fact ? item.period_fact.value : null;
      const flags = item.status_flags || {};
      const kind = ann.asset_kind || "general";
      const kindMeta = ASSET_KIND_META[kind] || ASSET_KIND_META.general;
      const title = ann.vendor || item.display_name;
      const brand = brandStyleFor(title);
      const equiv = amtVal?.amount_text ? formatNormalizedEquiv(amtVal.currency, amtVal.amount_text, targetCur) : "";

      let amtHtml = amtVal?.amount_text
        ? `<span class="sensitive num" style="font-weight:700">${esc(formatMoney(amtVal.currency, amtVal.amount_text))}</span>`
        : flags.is_csv_statement ? `<span class="micro-pill slate">${item.csv_row_count} 条流水</span>` : `<span style="color:var(--amber);font-weight:600">待补录</span>`;
      if (item.price_drift) {
        const up = item.price_drift.direction === "up";
        amtHtml += ` <span class="micro-pill ${up ? "rose" : "green"}">${up ? `+${Math.abs(item.price_drift.pct_change)}%` : `-${Math.abs(item.price_drift.pct_change)}%`}</span>`;
      }
      if (equiv) {
        amtHtml += `<span class="tbl-equiv sensitive num" title="按本地汇率估算，原币种不变">${esc(equiv)}</span>`;
      }

      let dateStr = perVal?.period_start ? `${perVal.period_start} — ${perVal.period_end}` : ann.bill_date || "—";
      if (kind === "hardware" && ann.warranty_end) dateStr = `保修至 ${ann.warranty_end}`;

      const acts = [];
      if (kind === "license" && ann.license_key) acts.push(`<button type="button" class="copy-key-pill" data-copy-key-sid="${esc(item.source_id)}">${ICO.copy} 密钥</button>`);
      const reimb = ann.reimburse_status && ann.reimburse_status !== "none" ? ann.reimburse_status : kind === "reimbursable" ? "pending" : null;
      if (reimb && REIMBURSE_META[reimb]) acts.push(`<button type="button" class="stamp-btn ${REIMBURSE_META[reimb].cls}" data-reimb-sid="${esc(item.source_id)}" data-reimb-cur="${esc(reimb)}">${REIMBURSE_META[reimb].label} ${ICO.refresh}</button>`);

      return `
        <tr tabindex="0" role="button" data-source-id="${esc(item.source_id)}">
          <td>
            <div class="tbl-id">
              <div class="brand-badge brand-badge-sm" style="background:${brand.bg}">${esc(brand.mark)}</div>
              <div>
                <strong>${esc(title)}</strong>
                <small class="sensitive">${esc([ann.plan_name, ann.account_label].filter(Boolean).join(" · "))}</small>
              </div>
            </div>
          </td>
          <td><span class="micro-pill ${kindMeta.pill}">${esc(kindMeta.label)}</span></td>
          <td style="color:var(--ink-2)">${esc(formatCycleLabel(subscriptionOfItem(item)?.billing_cycle || ann.billing_cycle, subscriptionOfItem(item)?.cadence_unit, subscriptionOfItem(item)?.cadence_count))}</td>
          <td class="right">${amtHtml}</td>
          <td style="font-size:12px;color:var(--ink-3);white-space:nowrap">${esc(dateStr)}</td>
          <td class="right"><div class="btn-row" style="justify-content:flex-end">${acts.join("") || (item.object_intact !== false ? "" : `<span class="micro-pill rose">校验异常</span>`)}</div></td>
        </tr>
      `;
    }).join("");

    const nameColTitle = state.collection === "subscription" ? `名称（共 ${list.length} 张账单）` : "名称";
    stage.innerHTML = `
      <div class="table-sheet">
        <table class="clean-table">
          <thead><tr><th>${nameColTitle}</th><th>类型</th><th>周期</th><th class="right">金额</th><th>日期 / 保修</th><th class="right">操作</th></tr></thead>
          <tbody>${rows}</tbody>
        </table>
      </div>
    `;
    bindStageActions(stage);
  }

  function bindStageActions(stage) {
    stage.querySelectorAll("[data-open-csv-view]").forEach((btn) => {
      btn.addEventListener("click", (e) => {
        e.stopPropagation();
        state.collection = "csv";
        renderAssetsPane(state.workspace);
      });
    });
    stage.querySelectorAll("[data-open-triage]").forEach((btn) => {
      btn.addEventListener("click", (e) => {
        e.stopPropagation();
        navigateTo("triage");
      });
    });
    stage.querySelectorAll("[data-copy-key-sid]").forEach((btn) => {
      btn.addEventListener("click", (e) => {
        e.stopPropagation();
        const found = (state.workspace.items || []).find((i) => i.source_id === btn.getAttribute("data-copy-key-sid"));
        if (found?.annotation?.license_key) copyLicenseKey(found.annotation.vendor || found.display_name, found.annotation.license_key, btn);
      });
    });
    stage.querySelectorAll("[data-reimb-sid]").forEach((btn) => {
      btn.addEventListener("click", (e) => {
        e.stopPropagation();
        cycleReimburseStatus(btn.getAttribute("data-reimb-sid"), btn.getAttribute("data-reimb-cur"));
      });
    });
    stage.querySelectorAll("[data-source-id]").forEach((el) => {
      const openItem = () => {
        const found = (state.workspace.items || []).find((i) => i.source_id === el.getAttribute("data-source-id"));
        if (found) openDrawer(found);
      };
      el.addEventListener("click", openItem);
      el.addEventListener("keydown", (e) => {
        if ((e.key === "Enter" || e.key === " ") && e.target === el) {
          e.preventDefault();
          openItem();
        }
      });
    });
  }

