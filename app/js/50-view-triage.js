  // --- View D: Light-Table Triage ---
  async function deleteSourcesBatch(sourceIds) {
    const cleanIds = [...new Set((sourceIds || []).filter(Boolean))];
    if (!cleanIds.length) return;
    const snap = await api("POST", "/api/sources/delete", { source_ids: cleanIds, today: localTodayStr() });
    const removedSet = new Set(cleanIds);
    for (const id of removedSet) {
      state.triageSkippedIds.delete(id);
      state.triageSelectedIds.delete(id);
      state.secondarySelectedIds.delete(id);
    }
    state.triageBatchConfirm = false;
    state.secondaryBatchConfirm = false;
    state.triageLastCheckedIdx = -1;
    state.secondaryLastCheckedIdx = -1;
    if (state.selectedSourceId && removedSet.has(state.selectedSourceId)) {
      closeDrawer();
    }
    state.workspace = snap;
    renderWorkspace();
    const removed = Number(snap.removed_count ?? cleanIds.length);
    showToast(removed === 1 ? "已删除该文件" : `已删除 ${removed} 份记录及原件`, "ok");
  }

  function getAllTriageItems(ws) {
    return (ws.items || []).filter((i) => {
      const f = i.status_flags || {};
      const conflicts = getConflictFlags(i);
      return Boolean(f.needs_manual_entry || conflicts.hasAnyConflict);
    });
  }

  function getTriageQueue(ws) {
    return getAllTriageItems(ws).filter((i) => !state.triageSkippedIds.has(i.source_id));
  }

  function renderTriagePane(ws) {
    const pane = $("pane-triage");
    const allPending = getAllTriageItems(ws);
    const queue = getTriageQueue(ws);
    if (allPending.length === 0) {
      state.triageBatchMode = false;
      state.triageSelectedIds.clear();
      state.triageBatchConfirm = false;
      state.triageLastCheckedIdx = -1;
    }

    if (state.triageBatchMode && allPending.length > 0) {
      if (state.activeNav === "triage") markScene(`triage|batch|${allPending.length}`);
      const validIds = new Set(allPending.map((i) => i.source_id));
      for (const id of [...state.triageSelectedIds]) {
        if (!validIds.has(id)) state.triageSelectedIds.delete(id);
      }
      if (state.triageSelectedIds.size === 0) state.triageBatchConfirm = false;
      const selCount = state.triageSelectedIds.size;
      const nonBillPending = allPending.filter((it) => it.non_bill_likely);
      const allSelected = selCount === allPending.length;

      const rowsHtml = allPending.map((it, idx) => {
        const ann = it.annotation || {};
        const conflicts = getConflictFlags(it);
        const title = ann.vendor || it.display_name;
        const brand = brandStyleFor(title);
        const reasonText = describeExtractionReason(it);
        const isSkipped = state.triageSkippedIds.has(it.source_id);
        const checked = state.triageSelectedIds.has(it.source_id);
        const meta = [
          it.display_name !== title ? it.display_name : "",
          formatBytes(it.byte_length),
          reasonText || (conflicts.hasAnyConflict ? "检测到多个候选待确认" : "尚未记录金额"),
        ].filter(Boolean).join(" · ");
        return `
          <div class="filing-strip ${checked ? "batch-selected" : ""}" data-tr-batch-sid="${esc(it.source_id)}" data-tr-batch-idx="${idx}" role="checkbox" aria-checked="${checked ? "true" : "false"}" tabindex="0">
            <div class="filing-left">
              <input type="checkbox" class="batch-check" ${checked ? "checked" : ""} aria-label="选择 ${esc(title)}">
              <div class="brand-badge brand-badge-sm" style="background:${brand.bg}">${esc(brand.mark)}</div>
              <div style="min-width:0">
                <div class="filing-title">${esc(title)}</div>
                <div class="filing-meta sensitive">${esc(meta)}</div>
              </div>
            </div>
            <div class="filing-right">
              ${it.non_bill_likely ? `<span class="micro-pill slate">疑似非账单</span>` : ""}
              ${isSkipped ? `<span class="micro-pill slate">已跳过</span>` : ""}
              <span class="micro-pill amber">${conflicts.hasAnyConflict ? "待确认" : "缺少金额"}</span>
              <button type="button" class="btn btn-ghost btn-xs" data-tr-preview-sid="${esc(it.source_id)}">查看</button>
            </div>
          </div>
        `;
      }).join("");

      const confirmHtml = state.triageBatchConfirm && selCount > 0
        ? `
          <div class="delete-confirm triage-top-confirm">
            <span>确定永久删除已选的 ${selCount} 份待处理记录和对应的加密原件吗？此操作不可撤销。</span>
            <div class="btn-row">
              <button type="button" id="btn-tr-batch-cancel" class="btn btn-ghost btn-sm">取消</button>
              <button type="button" id="btn-tr-batch-confirm" class="btn btn-rose btn-sm">确认删除 ${selCount} 份</button>
            </div>
          </div>
        `
        : "";

      pane.innerHTML = `
        <div class="folio-card triage-bar">
          <div style="display:flex;align-items:center;gap:10px;flex-wrap:wrap">
            <span class="micro-pill amber">共 ${allPending.length} 份待处理</span>
            <strong>勾选要清理的文件</strong>
            <span style="font-size:12px;color:var(--ink-3)">已选 ${selCount} 项 · 支持 Shift 连选</span>
          </div>
          <div class="btn-row">
            ${nonBillPending.length > 0 ? `<button type="button" id="btn-tr-batch-nonbill" class="btn btn-soft btn-sm">勾选疑似非账单 (${nonBillPending.length})</button>` : ""}
            <button type="button" id="btn-tr-batch-all" class="btn btn-ghost btn-sm">${allSelected ? "取消全选" : "全选全部"}</button>
            <button type="button" id="btn-tr-batch-delete" class="btn btn-rose btn-sm" ${selCount === 0 ? "disabled" : ""}>删除已选 (${selCount})</button>
            <button type="button" id="btn-tr-batch-exit" class="btn btn-soft btn-sm">返回逐条整理</button>
          </div>
        </div>
        ${confirmHtml}
        <div class="batch-list">${rowsHtml}</div>
      `;

      $("btn-tr-batch-nonbill")?.addEventListener("click", () => {
        nonBillPending.forEach((it) => state.triageSelectedIds.add(it.source_id));
        state.triageBatchConfirm = false;
        renderTriagePane(state.workspace);
      });
      $("btn-tr-batch-all").addEventListener("click", () => {
        if (allSelected) state.triageSelectedIds.clear();
        else allPending.forEach((it) => state.triageSelectedIds.add(it.source_id));
        state.triageBatchConfirm = false;
        renderTriagePane(state.workspace);
      });
      $("btn-tr-batch-exit").addEventListener("click", () => {
        state.triageBatchMode = false;
        state.triageBatchConfirm = false;
        renderTriagePane(state.workspace);
      });
      $("btn-tr-batch-delete").addEventListener("click", () => {
        if (state.triageSelectedIds.size === 0) return;
        state.triageBatchConfirm = true;
        renderTriagePane(state.workspace);
      });
      $("btn-tr-batch-cancel")?.addEventListener("click", () => {
        state.triageBatchConfirm = false;
        renderTriagePane(state.workspace);
      });
      $("btn-tr-batch-confirm")?.addEventListener("click", async () => {
        const ids = [...state.triageSelectedIds];
        if (!ids.length) return;
        const btn = $("btn-tr-batch-confirm");
        btn.disabled = true; btn.textContent = "删除中…";
        try {
          await deleteSourcesBatch(ids);
        } catch (err) {
          showToast(err.message || "批量删除失败", "error");
          btn.disabled = false; btn.textContent = `确认删除 ${ids.length} 份`;
        }
      });
      const toggleRow = (sid, idx, shiftKey) => {
        const wantChecked = !state.triageSelectedIds.has(sid);
        if (shiftKey && state.triageLastCheckedIdx >= 0 && state.triageLastCheckedIdx < allPending.length) {
          const [lo, hi] = [Math.min(state.triageLastCheckedIdx, idx), Math.max(state.triageLastCheckedIdx, idx)];
          for (let k = lo; k <= hi; k += 1) {
            if (wantChecked) state.triageSelectedIds.add(allPending[k].source_id);
            else state.triageSelectedIds.delete(allPending[k].source_id);
          }
        } else {
          if (wantChecked) state.triageSelectedIds.add(sid);
          else state.triageSelectedIds.delete(sid);
        }
        state.triageLastCheckedIdx = idx;
        state.triageBatchConfirm = false;
        renderTriagePane(state.workspace);
      };
      pane.querySelectorAll("[data-tr-preview-sid]").forEach((btn) => {
        btn.addEventListener("click", (e) => {
          e.stopPropagation();
          const found = (state.workspace.items || []).find((i) => i.source_id === btn.getAttribute("data-tr-preview-sid"));
          if (found) openDrawer(found);
        });
      });
      pane.querySelectorAll("[data-tr-batch-sid]").forEach((row) => {
        const sid = row.getAttribute("data-tr-batch-sid");
        const idx = Number(row.getAttribute("data-tr-batch-idx"));
        row.addEventListener("click", (e) => {
          if (e.target.closest("[data-tr-preview-sid]")) return;
          toggleRow(sid, idx, e.shiftKey);
        });
        row.addEventListener("keydown", (e) => {
          if ((e.key === " " || e.key === "Enter") && e.target === row) {
            e.preventDefault();
            toggleRow(sid, idx, e.shiftKey);
          }
        });
      });
      return;
    }

    if (state.activeNav === "triage") markScene(`triage|${queue[0]?.source_id || "done"}`);
    if (!queue.length) {
      const skipped = allPending.length;
      pane.innerHTML = `
        <div class="empty-gallery">
          <div class="empty-emblem twinkle" style="background:var(--green-bg);color:var(--green)">${ICO.sparkle}</div>
          <h3>${skipped > 0 ? "其余待处理项已跳过" : "待处理项已清空"}</h3>
          <p>以后导入扫描件、截图或金额有歧义的账单时，可以在这里对照原件补充信息。</p>
          <div class="btn-row" style="justify-content:center">
            ${skipped > 0 ? `<button type="button" id="btn-reset-skip" class="btn btn-soft btn-sm">重新查看跳过的 ${skipped} 项</button><button type="button" id="btn-triage-batch-from-empty" class="btn btn-ghost btn-sm">批量清理 (${skipped})</button>` : `<button type="button" id="btn-back-assets" class="btn btn-ink btn-sm">返回账本</button>`}
          </div>
        </div>
      `;
      if ($("btn-reset-skip")) $("btn-reset-skip").addEventListener("click", () => { state.triageSkippedIds.clear(); syncTriageBadge(ws); renderTriagePane(ws); });
      if ($("btn-triage-batch-from-empty")) $("btn-triage-batch-from-empty").addEventListener("click", () => { state.triageBatchMode = true; state.triageSelectedIds.clear(); renderTriagePane(ws); });
      if ($("btn-back-assets")) $("btn-back-assets").addEventListener("click", () => navigateTo("assets", "all"));
      return;
    }

    const item = queue[0];
    const ann = item.annotation || {};
    const amtFact = item.amount_fact?.value || null;
    const perFact = item.period_fact?.value || null;
    const conflicts = getConflictFlags(item);
    const amountCands = getAmountCandidates(item);
    const periodCands = getPeriodCandidates(item);
    const reasonText = describeExtractionReason(item);

    const baseMime = (item.media_type || "").split(";")[0].trim().toLowerCase();
    const isImage = IMAGE_PREVIEW_MIMES.has(baseMime);
    const isHeic = baseMime === "image/heic" || baseMime === "image/heif" || /\.(heic|heif)$/i.test(item.display_name || "");
    const isPdf = baseMime === "application/pdf";
    const hasRichPreview = isPdf || isImage || isHeic || baseMime === "text/html" || EMAIL_PREVIEW_MIMES.has(baseMime);
    const previewHtml = hasRichPreview
      ? `<div class="preview-loading" style="padding:24px;text-align:center;color:var(--ink-3);font-size:13px">原件加载中…</div>`
      : `<pre id="triage-text-preview" class="code-sheet" style="margin:0">加载中…</pre>`;

    const supportedCurs = state.bootstrap?.currencies || FX_CURRENCIES;
    const candCur = amountCands.find((c) => c.currency && supportedCurs.includes(c.currency))?.currency || "";
    const defaultCur = (amtFact?.currency && supportedCurs.includes(amtFact.currency))
      ? amtFact.currency
      : (candCur || "CNY");
    const curs = supportedCurs
      .map((c) => `<option value="${esc(c)}" ${c === defaultCur ? "selected" : ""}>${esc(c)} ${esc(CURRENCY_SYMBOLS[c] || "")}</option>`).join("");

    const initialKind = ann.asset_kind || (ann.billing_cycle && ["monthly", "yearly", "quarterly", "weekly"].includes(ann.billing_cycle) ? "subscription" : "general");
    const initialCycle = (ann.billing_cycle && ann.billing_cycle !== "unknown")
      ? ann.billing_cycle
      : (initialKind === "hardware" || initialKind === "license" ? "one_time" : "monthly");
    const initialAcc = ann.account_label || "个人";
    const showPeriodFields = conflicts.hasPeriodConflict || Boolean(perFact?.period_start || perFact?.period_end);

    let conflictWarning = "";
    if (conflicts.hasAmountConflict && conflicts.hasPeriodConflict) {
      conflictWarning = "检测到多个候选金额和服务周期，请对照左侧原件选择或填写。";
    } else if (conflicts.hasAmountConflict) {
      conflictWarning = "检测到多个候选金额，请一键采用下方候选或对照左侧原件填写真实金额。";
    } else if (conflicts.hasPeriodConflict) {
      conflictWarning = "检测到多个候选服务周期，请一键采用下方周期或手动填写服务起止日期。";
    }

    const amountCandHtml = amountCands.length > 0 && (conflicts.hasAmountConflict || !amtFact)
      ? `
        <div class="cand-box">
          <span class="cand-box-lbl">识别到的候选金额（点一下直接填入）</span>
          <div class="cand-chips">
            ${amountCands.map((c, idx) => `
              <button type="button" class="cand-chip" data-tr-pick-amt="${esc(c.amount_text)}" data-tr-pick-cur="${esc(c.currency || defaultCur)}" data-cand-idx="${idx}" title="${esc(c.excerpt || "")}">
                采用 ${esc(formatMoneyShort(c.currency || defaultCur, c.amount_text))}${c.currency ? ` <small>${esc(c.currency)}</small>` : ""}
              </button>
            `).join("")}
          </div>
        </div>
      `
      : "";

    const periodCandHtml = periodCands.length > 0 && conflicts.hasPeriodConflict
      ? `
        <div class="cand-box">
          <span class="cand-box-lbl">识别到的候选服务周期（点一下直接填入）</span>
          <div class="cand-chips">
            ${periodCands.map((p) => `
              <button type="button" class="cand-chip" data-tr-pick-ps="${esc(p.period_start)}" data-tr-pick-pe="${esc(p.period_end)}" title="${esc(p.excerpt || "")}">
                采用 ${esc(p.period_start)} — ${esc(p.period_end)}
              </button>
            `).join("")}
          </div>
        </div>
      `
      : "";

    const previewActions = `
      <div class="btn-row">
        <button type="button" id="btn-triage-redact" class="btn btn-soft btn-sm">脱敏导出</button>
        <button type="button" id="btn-triage-dl-raw" class="btn btn-soft btn-sm">下载原件</button>
        ${hasRichPreview && (!isImage || state.bootstrap?.features?.ocr_available) && !isHeic ? `<button type="button" id="btn-triage-toggle-text" class="btn btn-ghost btn-sm">${isImage ? "查看 OCR 文字" : "查看纯文本"}</button>` : ""}
      </div>
    `;

    pane.innerHTML = `
      <div class="folio-card triage-bar">
        <div style="display:flex;align-items:center;gap:10px;flex-wrap:wrap">
          <span class="micro-pill amber">剩余 ${queue.length} 份</span>
          <strong>${esc(item.display_name)}</strong>
          <span style="font-size:12px;color:var(--ink-3)">填完按 Enter 自动切下一张</span>
        </div>
        <div class="btn-row">
          <button type="button" id="btn-triage-batch-open" class="btn btn-soft btn-sm">批量清理${allPending.length > 1 ? ` (${allPending.length})` : ""}</button>
          <button type="button" id="btn-triage-skip" class="btn btn-ghost btn-sm">暂时跳过</button>
          <button type="button" id="btn-triage-top-delete" class="btn btn-ghost btn-sm" style="color:var(--rose)">删除此条</button>
        </div>
      </div>
      <div id="tr-top-delete-confirm" class="delete-confirm triage-top-confirm hidden">
        <span>确定永久删除「${esc(item.display_name)}」和对应的加密原件吗？</span>
        <div class="btn-row">
          <button type="button" id="btn-tr-top-cancel-delete" class="btn btn-ghost btn-sm">取消</button>
          <button type="button" id="btn-tr-top-confirm-delete" class="btn btn-rose btn-sm">确认删除</button>
        </div>
      </div>
      <div class="triage-split">
        <div class="folio-card pad-24">
          <div class="triage-preview-head">
            <div class="micro-eyebrow">原件预览 · ${formatBytes(item.byte_length)}${isImage ? " · 点击图片可放大" : ""}</div>
            ${previewActions}
          </div>
          <div class="preview-frame ${isImage ? "is-image" : ""}" data-triage-preview style="margin-bottom:0">${previewHtml}</div>
          <pre id="triage-fallback-text" class="code-sheet hidden" style="margin:12px 0 0"></pre>
        </div>
        <div class="folio-card pad-24">
          <div style="display:flex;align-items:center;justify-content:space-between;gap:10px;margin-bottom:14px;flex-wrap:wrap">
            <h3 class="folio-h3" style="margin:0">补充信息</h3>
            <button type="button" id="btn-triage-ai-prefill" class="btn btn-soft btn-xs" title="使用已配置的本机或远程 AI 模型预填表单，并核对原文数字">${ws.ai_config?.enabled ? "AI 辅助预填" : "配置 AI 辅助"}</button>
          </div>
          <div id="triage-ai-banner" class="ai-assist-banner hidden"></div>
          ${conflictWarning ? `<div class="warning-note" style="margin-bottom:12px">${esc(conflictWarning)}</div>` : ""}
          ${reasonText && reasonText !== conflictWarning ? `<div class="triage-reason-note">${esc(reasonText)}</div>` : ""}
          ${amountCandHtml}
          ${periodCandHtml}
          <form id="form-triage" class="form-stack">
            <div class="field">
              <span>资产类型</span>
              <div class="seg-pill kind-seg" role="radiogroup" aria-label="选择资产类型">
                <button type="button" class="seg-btn ${initialKind === "subscription" ? "active" : ""}" data-tr-kind="subscription">周期订阅</button>
                <button type="button" class="seg-btn ${initialKind === "license" ? "active" : ""}" data-tr-kind="license">买断授权</button>
                <button type="button" class="seg-btn ${initialKind === "hardware" ? "active" : ""}" data-tr-kind="hardware">硬件保修</button>
                <button type="button" class="seg-btn ${initialKind === "reimbursable" ? "active" : ""}" data-tr-kind="reimbursable">报销凭证</button>
                <button type="button" class="seg-btn ${initialKind === "general" ? "active" : ""}" data-tr-kind="general">普通账单</button>
              </div>
            </div>
            <div class="grid-2">
              <label class="field"><span>商家 / 服务名</span><input id="tr-vendor" type="text" value="${esc(ann.vendor || "")}" placeholder="如 JetBrains、Apple、电信宽带" required></label>
              <label class="field"><span>套餐 / 型号（可选）</span><input id="tr-plan" type="text" value="${esc(ann.plan_name || "")}" placeholder="如 Pro 会员、2TB、16G+512G"></label>
            </div>
            <div class="grid-2">
              <label class="field"><span>币种</span><select id="tr-currency">${curs}</select></label>
              <label class="field"><span>金额</span><input id="tr-amount" type="text" inputmode="decimal" value="${esc(amtFact?.amount_text || "")}" placeholder="如 98.00（支持直接粘贴 ¥98.00）" required></label>
            </div>
            ${showPeriodFields ? `
              <div class="grid-2">
                <label class="field"><span>服务周期开始${conflicts.hasPeriodConflict ? " *" : ""}</span><input id="tr-period-start" type="date" value="${esc(perFact?.period_start || "")}" ${conflicts.hasPeriodConflict ? "required" : ""}></label>
                <label class="field"><span>服务周期结束${conflicts.hasPeriodConflict ? " *" : ""}</span><input id="tr-period-end" type="date" value="${esc(perFact?.period_end || "")}" ${conflicts.hasPeriodConflict ? "required" : ""}></label>
              </div>
            ` : ""}
            <div class="chip-strip">
              <span class="chip-strip-lbl">周期</span>
              ${["monthly", "yearly", "quarterly", "weekly", "one_time"].map((c) => `<button type="button" class="tap-chip ${initialCycle === c ? "active" : ""}" data-tr-cycle="${c}">${CYCLE_LABELS[c]}</button>`).join("")}
            </div>
            <div class="chip-strip">
              <span class="chip-strip-lbl">账号</span>
              ${["个人", "公司工作", "家庭共享"].map((a) => `<button type="button" class="tap-chip ${initialAcc === a ? "active" : ""}" data-tr-acc="${a}">${a}</button>`).join("")}
            </div>
            <div class="chip-strip">
              <span class="chip-strip-lbl">分类</span>
              ${["AI 工具", "数码硬件", "云存储", "开发工具", "办公效率"].map((k) => `<button type="button" class="tap-chip ${ann.category === k ? "active" : ""}" data-tr-cat="${k}">${k}</button>`).join("")}
            </div>
            <div class="grid-2">
              <label class="field"><span>归属账号</span><input id="tr-account" type="text" value="${esc(initialAcc)}"></label>
              <label class="field"><span>分类</span><input id="tr-category" type="text" list="category-presets" value="${esc(ann.category || "")}"></label>
            </div>
            <div class="grid-2">
              <label class="field"><span>账单日期（可选）</span><input id="tr-date" type="date" value="${esc(ann.bill_date || "")}"></label>
              <label class="field"><span>备注（可选）</span><input id="tr-notes" type="text" value="${esc(ann.notes || "")}" placeholder="如 自动续费提醒、报销单号"></label>
            </div>
            <button id="btn-triage-save" class="btn btn-ink btn-lg btn-block" type="submit">保存并切下一张</button>
            <div class="triage-danger">
              <button type="button" id="btn-tr-ask-delete" class="danger-text-btn">删除此文件…</button>
              <div id="tr-delete-confirm" class="delete-confirm hidden">
                <span>确定永久删除这份原件和记录吗？</span>
                <div class="btn-row">
                  <button type="button" id="btn-tr-cancel-delete" class="btn btn-ghost btn-sm">取消</button>
                  <button type="button" id="btn-tr-confirm-delete" class="btn btn-rose btn-sm">确认删除</button>
                </div>
              </div>
            </div>
          </form>
        </div>
      </div>
    `;

    const targetSid = item.source_id;
    $("btn-triage-redact")?.addEventListener("click", () => {
      openDrawer(item, "redact");
    });
    $("btn-triage-dl-raw").addEventListener("click", () => {
      downloadAuthedFile(`/api/sources/${encodeURIComponent(targetSid)}/raw?download=1`, item.display_name);
    });
    const toggleTextBtn = $("btn-triage-toggle-text");
    if (toggleTextBtn) {
      let textLoaded = false;
      let textVisible = false;
      toggleTextBtn.addEventListener("click", async () => {
        const pre = $("triage-fallback-text");
        textVisible = !textVisible;
        pre.classList.toggle("hidden", !textVisible);
        toggleTextBtn.textContent = textVisible ? "收起纯文本" : "查看纯文本";
        if (textVisible && !textLoaded) {
          pre.textContent = "纯文本加载中…";
          try {
            const res = await api("GET", `/api/sources/${encodeURIComponent(targetSid)}/text`);
            if (getTriageQueue(state.workspace || {})[0]?.source_id === targetSid) {
              pre.textContent = res.text || "（无纯文本预览，可点击「下载原件」查看）";
              textLoaded = true;
            }
          } catch (err) {
            if (getTriageQueue(state.workspace || {})[0]?.source_id === targetSid) {
              pre.textContent = `纯文本加载失败：${err.message || "无法读取"}（请点击「下载原件」查看）`;
            }
          }
        }
      });
    }

    if (hasRichPreview) {
      loadAuthedPreviewInto(pane.querySelector("[data-triage-preview]"), item);
    } else if ($("triage-text-preview")) {
      api("GET", `/api/sources/${encodeURIComponent(targetSid)}/text`)
        .then((res) => {
          const el = $("triage-text-preview");
          const curQueue = getTriageQueue(state.workspace || {});
          if (el && curQueue[0]?.source_id === targetSid) {
            el.textContent = res.text || "（无纯文本预览，可点击上方「下载原件」查看）";
          }
        })
        .catch((err) => {
          const el = $("triage-text-preview");
          const curQueue = getTriageQueue(state.workspace || {});
          if (el && curQueue[0]?.source_id === targetSid) {
            el.textContent = `纯文本加载失败：${err.message || "无法读取"}（可点击上方「下载原件」查看）`;
          }
        });
    }

    let chosenKind = initialKind;
    let chosenCycle = initialCycle;
    const syncCycleUi = (nextCycle) => {
      chosenCycle = nextCycle;
      pane.querySelectorAll("[data-tr-cycle]").forEach((x) => x.classList.toggle("active", x.getAttribute("data-tr-cycle") === chosenCycle));
    };
    pane.querySelectorAll("[data-tr-kind]").forEach((b) => b.addEventListener("click", () => {
      chosenKind = b.getAttribute("data-tr-kind");
      pane.querySelectorAll("[data-tr-kind]").forEach((x) => x.classList.toggle("active", x === b));
      if (chosenKind === "hardware" || chosenKind === "license") syncCycleUi("one_time");
      else if (chosenKind === "subscription" && chosenCycle === "one_time") syncCycleUi("monthly");
    }));
    pane.querySelectorAll("[data-tr-cycle]").forEach((b) => b.addEventListener("click", () => {
      syncCycleUi(b.getAttribute("data-tr-cycle"));
    }));
    pane.querySelectorAll("[data-tr-acc]").forEach((b) => b.addEventListener("click", () => {
      $("tr-account").value = b.getAttribute("data-tr-acc");
      pane.querySelectorAll("[data-tr-acc]").forEach((x) => x.classList.toggle("active", x === b));
    }));
    pane.querySelectorAll("[data-tr-cat]").forEach((b) => b.addEventListener("click", () => {
      $("tr-category").value = b.getAttribute("data-tr-cat");
      pane.querySelectorAll("[data-tr-cat]").forEach((x) => x.classList.toggle("active", x === b));
    }));
    pane.querySelectorAll("[data-tr-pick-amt]").forEach((b) => b.addEventListener("click", () => {
      const pickAmt = b.getAttribute("data-tr-pick-amt") || "";
      const pickCur = b.getAttribute("data-tr-pick-cur") || "";
      if (pickCur && [...$("tr-currency").options].some((o) => o.value === pickCur)) $("tr-currency").value = pickCur;
      $("tr-amount").value = pickAmt;
      pane.querySelectorAll("[data-tr-pick-amt]").forEach((x) => x.classList.toggle("active", x === b));
      $("tr-amount").focus();
    }));
    pane.querySelectorAll("[data-tr-pick-ps]").forEach((b) => b.addEventListener("click", () => {
      const ps = b.getAttribute("data-tr-pick-ps") || "";
      const pe = b.getAttribute("data-tr-pick-pe") || "";
      if ($("tr-period-start")) $("tr-period-start").value = ps;
      if ($("tr-period-end")) $("tr-period-end").value = pe;
      pane.querySelectorAll("[data-tr-pick-ps]").forEach((x) => x.classList.toggle("active", x === b));
    }));

    $("btn-triage-batch-open")?.addEventListener("click", () => {
      state.triageBatchMode = true;
      state.triageSelectedIds.clear();
      state.triageBatchConfirm = false;
      state.triageLastCheckedIdx = -1;
      renderTriagePane(state.workspace);
    });
    $("btn-triage-top-delete")?.addEventListener("click", () => {
      $("tr-top-delete-confirm")?.classList.remove("hidden");
    });
    $("btn-tr-top-cancel-delete")?.addEventListener("click", () => {
      $("tr-top-delete-confirm")?.classList.add("hidden");
    });
    $("btn-tr-top-confirm-delete")?.addEventListener("click", async () => {
      const btn = $("btn-tr-top-confirm-delete");
      btn.disabled = true; btn.textContent = "删除中…";
      try {
        await deleteSourcesBatch([targetSid]);
      } catch (err) {
        showToast(err.message, "error");
        btn.disabled = false; btn.textContent = "确认删除";
      }
    });

    $("btn-tr-ask-delete").addEventListener("click", () => {
      $("btn-tr-ask-delete").classList.add("hidden");
      $("tr-delete-confirm").classList.remove("hidden");
    });
    $("btn-tr-cancel-delete").addEventListener("click", () => {
      $("tr-delete-confirm").classList.add("hidden");
      $("btn-tr-ask-delete").classList.remove("hidden");
    });
    $("btn-tr-confirm-delete").addEventListener("click", async () => {
      const btn = $("btn-tr-confirm-delete");
      btn.disabled = true; btn.textContent = "删除中…";
      try {
        await deleteSourcesBatch([targetSid]);
      } catch (err) {
        showToast(err.message, "error");
        btn.disabled = false; btn.textContent = "确认删除";
      }
    });

    let aiSuggestedPromo = null;
    $("btn-triage-ai-prefill")?.addEventListener("click", async () => {
      if (!state.workspace?.ai_config?.enabled) {
        navigateTo("security");
        $("card-ai-assist")?.scrollIntoView({ behavior: "smooth", block: "center" });
        showToast("请先开启并保存本机或远程 AI 辅助配置", "ok");
        return;
      }
      const btn = $("btn-triage-ai-prefill");
      const banner = $("triage-ai-banner");
      btn.disabled = true; btn.textContent = "AI 识别中…";
      try {
        const res = await api("POST", "/api/sources/ai-extract", { source_id: targetSid });
        const sug = res.suggestion || {};
        const gr = res.grounding || {};
        if (sug.vendor) $("tr-vendor").value = sug.vendor;
        if (sug.plan_name) $("tr-plan").value = sug.plan_name;
        if (sug.asset_kind && ["subscription", "license", "hardware", "reimbursable", "general"].includes(sug.asset_kind)) {
          chosenKind = sug.asset_kind;
          pane.querySelectorAll("[data-tr-kind]").forEach((x) => x.classList.toggle("active", x.getAttribute("data-tr-kind") === chosenKind));
        }
        if (sug.billing_cycle && ["monthly", "yearly", "quarterly", "weekly", "one_time"].includes(sug.billing_cycle)) {
          syncCycleUi(sug.billing_cycle);
        }
        if (sug.currency && [...$("tr-currency").options].some((o) => o.value === sug.currency)) {
          $("tr-currency").value = sug.currency;
        }
        if (sug.amount_text) $("tr-amount").value = sug.amount_text;
        if (sug.account_label) $("tr-account").value = sug.account_label;
        if (sug.category) $("tr-category").value = sug.category;
        if (sug.bill_date) $("tr-date").value = sug.bill_date;

        aiSuggestedPromo = (sug.promo_cycles && sug.regular_amount_text && sug.amount_text && sug.regular_amount_text !== sug.amount_text)
          ? {
              cycles: Number(sug.promo_cycles),
              introAmount: sug.amount_text,
              regularAmount: sug.regular_amount_text,
              currency: sug.currency || $("tr-currency").value || "CNY",
              stepUpDate: sug.step_up_date || null,
            }
          : null;

        const pills = [];
        pills.push(`<span class="micro-pill ${res.is_loopback ? "green" : "slate"}">${res.is_loopback ? "本机模型" : "远程 HTTPS"} · ${esc(res.model || "")}</span>`);
        if (sug.amount_text) {
          pills.push(`<span class="micro-pill ${gr.amount_grounded ? "green" : "amber"}">${gr.amount_grounded ? "金额已核对原文" : "金额未匹配原文"}</span>`);
        }
        if (sug.bill_date) {
          pills.push(`<span class="micro-pill ${gr.date_grounded ? "green" : "amber"}">${gr.date_grounded ? "日期已核对原文" : "日期未匹配原文"}</span>`);
        }
        const warnLines = Array.isArray(gr.warnings) ? gr.warnings : [];
        const promoChkHtml = aiSuggestedPromo
          ? `<label class="check-row" style="margin-top:2px"><input id="tr-ai-apply-promo" type="checkbox" checked><span>同时保存优惠变价：前 ${aiSuggestedPromo.cycles} 期 ${esc(aiSuggestedPromo.currency)} ${esc(aiSuggestedPromo.introAmount)} → ${aiSuggestedPromo.stepUpDate ? `${esc(aiSuggestedPromo.stepUpDate)} 起 ` : ""}${esc(aiSuggestedPromo.currency)} ${esc(aiSuggestedPromo.regularAmount)}</span></label>`
          : "";
        banner.className = `ai-assist-banner${warnLines.length ? " has-warn" : ""}`;
        banner.innerHTML = `
          <div class="ai-assist-pills">${pills.join("")}</div>
          ${sug.evidence_excerpt ? `<div class="ai-assist-excerpt">${esc(sug.evidence_excerpt)}</div>` : ""}
          ${warnLines.map((w) => `<div style="color:var(--amber);font-weight:600">${esc(w)}</div>`).join("")}
          ${promoChkHtml}
          <div style="color:var(--ink-3)">已预填下方表单，请对照左侧原件核对后点击「保存并切下一张」。</div>
        `;
        banner.classList.remove("hidden");
        showToast("AI 已预填表单，请核对后保存", "ok");
      } catch (err) {
        showToast(err.message || "AI 辅助识别失败", "error");
      } finally {
        btn.disabled = false; btn.textContent = "AI 辅助预填";
      }
    });

    $("btn-triage-skip").addEventListener("click", () => { state.triageSkippedIds.add(item.source_id); syncTriageBadge(ws); renderTriagePane(ws); });
    $("form-triage").addEventListener("submit", async (e) => {
      e.preventDefault();
      const cleanedAmt = sanitizeAmountInput($("tr-amount").value);
      $("tr-amount").value = cleanedAmt;
      const ps = $("tr-period-start") ? $("tr-period-start").value.trim() : "";
      const pe = $("tr-period-end") ? $("tr-period-end").value.trim() : "";
      if (conflicts.hasPeriodConflict && (!ps || !pe)) {
        showToast("请填写服务周期开始与结束日期以消除周期冲突", "error");
        ($("tr-period-start") || $("tr-amount")).focus();
        return;
      }
      const btn = $("btn-triage-save");
      btn.disabled = true; btn.textContent = "保存中…";
      try {
        const payload = {
          source_id: item.source_id,
          vendor: $("tr-vendor").value,
          plan_name: $("tr-plan").value,
          asset_kind: chosenKind,
          account_label: $("tr-account").value,
          billing_cycle: chosenCycle,
          currency: $("tr-currency").value,
          amount_text: cleanedAmt,
          category: $("tr-category").value,
          bill_date: $("tr-date").value,
          notes: $("tr-notes").value,
          today: localTodayStr(),
        };
        if (ps && pe) {
          payload.period_start = ps;
          payload.period_end = pe;
        }
        if (aiSuggestedPromo && chosenKind === "subscription" && $("tr-ai-apply-promo")?.checked) {
          const cur = $("tr-currency").value || aiSuggestedPromo.currency;
          const bDate = $("tr-date").value || null;
          payload.phases = [
            {
              phase_kind: cleanedAmt === "0.00" ? "trial" : "promo",
              amount_text: cleanedAmt || aiSuggestedPromo.introAmount,
              currency: cur,
              starts_on: bDate,
              ends_on: aiSuggestedPromo.stepUpDate || null,
              cycle_count: aiSuggestedPromo.cycles,
            },
            {
              phase_kind: "regular",
              amount_text: aiSuggestedPromo.regularAmount,
              currency: cur,
              starts_on: aiSuggestedPromo.stepUpDate || null,
            },
          ];
        }
        const snap = await api("POST", "/api/sources/save", payload);
        state.workspace = snap; renderWorkspace();
        if (getTriageQueue(snap).length === 0) { launchConfetti(); showToast("待整理项全部清空，干得漂亮", "ok"); }
        else showToast("已保存，进入下一项", "ok");
      } catch (err) {
        showToast(err.message, "error"); btn.disabled = false; btn.textContent = "保存并切下一张";
      }
    });
    if (conflicts.hasPeriodConflict && !conflicts.hasAmountConflict && $("tr-period-start")) {
      $("tr-period-start").focus();
    } else {
      $("tr-vendor").focus();
    }
  }

