  async function updateSubscriptionStatus(subscriptionId, lifecycleStatus, extra = {}) {
    if (!subscriptionId) return;
    try {
      const payload = {
        subscription_id: subscriptionId,
        lifecycle_status: lifecycleStatus,
        today: localTodayStr(),
        ...extra,
      };
      const snap = await api("POST", "/api/subscriptions/status", payload);
      state.workspace = snap;
      state.drawerCancelOpen = false;
      renderWorkspace();
      if (state.selectedSourceId) {
        const ref = (snap.items || []).find((i) => i.source_id === state.selectedSourceId);
        if (ref) renderDrawer(ref);
      }
      const lbl = LIFECYCLE_META[lifecycleStatus]?.label || lifecycleStatus;
      showToast(`已更新订阅状态为「${lbl}」`, "ok");
    } catch (err) {
      showToast(err.message || "更新订阅状态失败", "error");
    }
  }

  // 详情“先读后改”：大号原币种金额、订阅计划与一键生命周期操作、原件与校验结果、同一订阅的历史账单
  function renderDrawerSummary(item) {
    const box = $("dpane-summary");
    const ann = item.annotation || {};
    const amt = item.amount_fact?.value;
    const per = item.period_fact?.value;
    const flags = item.status_flags || {};
    const conflicts = getConflictFlags(item);
    const kind = ann.asset_kind || "general";
    const km = ASSET_KIND_META[kind] || ASSET_KIND_META.general;
    const group = groupOfItem(item.source_id);
    const sub = group?.sub || subscriptionOfItem(item);
    const cycleLbl = kind === "hardware"
      ? "一次购入"
      : kind === "license"
        ? "终身买断"
        : formatCycleLabel(sub?.billing_cycle || ann.billing_cycle, sub?.cadence_unit, sub?.cadence_count);
    const targetCur = effectiveBaseCurrency(state.workspace);
    const equiv = amt?.amount_text ? formatNormalizedEquiv(amt.currency, amt.amount_text, targetCur) : "";

    const chips = [`<span class="micro-pill ${km.pill}">${esc(km.label)}</span>`];
    if (sub && sub.lifecycle_status && LIFECYCLE_META[sub.lifecycle_status]) {
      const lm = LIFECYCLE_META[sub.lifecycle_status];
      chips.push(`<span class="micro-pill ${lm.pill}">${esc(lm.label)}</span>`);
    }
    if (sub && sub.auto_renew === false && sub.lifecycle_status === "active") {
      chips.push(`<span class="micro-pill slate">到期不续</span>`);
    }
    if (item.price_drift) {
      const up = item.price_drift.direction === "up";
      chips.push(`<span class="micro-pill ${up ? "rose" : "green"}">较上期 ${up ? "↑" : "↓"} ${Math.abs(item.price_drift.pct_change)}%</span>`);
    }
    if (item.is_addon_or_prorated) chips.push(`<span class="micro-pill slate">加购 / 折算账单</span>`);
    if (conflicts.hasAmountConflict) chips.push(`<span class="micro-pill amber">金额待确认</span>`);
    if (conflicts.hasPeriodConflict) chips.push(`<span class="micro-pill amber">服务周期待确认</span>`);
    if (flags.needs_manual_entry) chips.push(`<span class="micro-pill amber">缺少金额</span>`);
    if (isActiveCreditWarning(item)) chips.push(`<span class="micro-pill amber">退款 / 未付订单，未计入</span>`);
    const st = reimbStatusOf(item);
    if (st) chips.push(`<span class="micro-pill ${st === "reimbursed" ? "green" : st === "submitted" ? "blue" : "amber"}">报销 · ${esc(REIMBURSE_META[st].label)}</span>`);

    // 阶段定价提醒条
    let planBannerHtml = "";
    if (sub && sub.current_phase && sub.next_phase && (sub.current_phase.phase_kind === "promo" || sub.current_phase.phase_kind === "trial") && sub.lifecycle_status !== "cancelled" && sub.lifecycle_status !== "paused") {
      const curCur = sub.current_phase.currency || sub.upcoming_currency || "CNY";
      const nxtCur = sub.next_phase.currency || curCur;
      const trans = sub.phase_transition_date || "下阶段";
      const stageName = sub.current_phase.phase_kind === "trial" ? "试用期" : "优惠低价期";
      planBannerHtml = `<div class="ds-plan-banner sensitive">当前处于${stageName}（${esc(formatMoneyShort(curCur, sub.current_phase.amount_text))}/${esc(cycleLbl)}），将于 <strong>${esc(trans)}</strong> 起恢复为 <strong>${esc(formatMoneyShort(nxtCur, sub.next_phase.amount_text))}/${esc(cycleLbl)}</strong></div>`;
    }

    // 1-Click 订阅生命周期控制条
    let lifecycleBarHtml = "";
    if (kind === "subscription" && sub?.subscription_id) {
      const curSt = sub.lifecycle_status || "active";
      const isInactive = curSt === "cancelled" || curSt === "paused" || curSt === "cancel_at_period_end";
      const defCancelDate = sub.cancel_effective_date || sub.next_billing_date || per?.period_end || localTodayStr();
      const cancelInlineHtml = state.drawerCancelOpen
        ? `
          <div class="ds-cancel-inline">
            <label style="display:inline-flex;align-items:center;gap:6px">
              <span>服务可用至：</span>
              <input id="ds-cancel-eff-date" type="date" value="${esc(defCancelDate)}">
            </label>
            <button type="button" id="btn-ds-confirm-cancel-end" class="btn btn-ink btn-xs">确认已取消（可用至该日）</button>
            <button type="button" id="btn-ds-confirm-cancel-now" class="btn btn-rose btn-xs">立即标为已停用</button>
            <button type="button" id="btn-ds-abort-cancel" class="btn btn-ghost btn-xs">取消</button>
          </div>
        `
        : "";
      lifecycleBarHtml = `
        <div class="ds-lifecycle-bar">
          <div class="ds-lifecycle-row">
            <span class="ds-lifecycle-lbl">订阅状态：<strong style="color:var(--ink)">${esc(LIFECYCLE_META[curSt]?.label || curSt)}</strong>${curSt === "cancel_at_period_end" && sub.cancel_effective_date ? `（可用至 ${esc(sub.cancel_effective_date)}）` : ""}</span>
            <div class="btn-row">
              ${!isInactive
                ? `<button type="button" id="btn-ds-ask-cancel" class="btn btn-soft btn-xs">标记已取消续费</button>
                   <button type="button" id="btn-ds-pause" class="btn btn-ghost btn-xs">暂停</button>`
                : `<button type="button" id="btn-ds-resume" class="btn btn-ink btn-xs">恢复在订</button>
                   ${curSt === "cancel_at_period_end" ? `<button type="button" id="btn-ds-stop-now" class="btn btn-ghost btn-xs">标为已停用</button>` : ""}`}
            </div>
          </div>
          ${cancelInlineHtml}
        </div>
      `;
    }

    const prov = extractCsvProvenance(item);
    const parentCsv = prov ? (state.workspace?.items || []).find((i) => i.source_id === prov.parent_source_id) : null;

    const rows = [];
    const add = (k, v, sensitive) => { if (v) rows.push(`<dt>${k}</dt><dd class="${sensitive ? "sensitive" : ""}">${v}</dd>`); };
    add("账号", esc(sub?.account_label || ann.account_label), true);
    add("分类", esc(sub?.category || ann.category));
    add("账单日期", esc(ann.bill_date));
    if (per?.period_start) add("发票覆盖期", `${esc(per.period_start)} — ${esc(per.period_end)}`);
    if (sub) {
      add("续费方式", sub.auto_renew === false ? "到期不续" : "自动续费");
      if (sub.next_billing_date && sub.lifecycle_status !== "cancelled" && sub.lifecycle_status !== "paused") {
        const dLeft = typeof sub.days_until_next === "number" ? sub.days_until_next : localCalendarDaysDiff(sub.next_billing_date);
        const nxtAmt = sub.upcoming_amount_text && sub.upcoming_currency ? ` · ${formatMoneyShort(sub.upcoming_currency, sub.upcoming_amount_text)}` : "";
        add("下次扣费", `${esc(sub.next_billing_date)}（${esc(relDayLabel(dLeft))}）${esc(nxtAmt)}`, true);
      }
      if (sub.forward_12m_cents > 0 && sub.upcoming_currency) {
        const norm12 = formatNormalizedEquiv(sub.upcoming_currency, centsToText(sub.forward_12m_cents), targetCur);
        add("未来 12 月", `${esc(formatMoney(sub.upcoming_currency, centsToText(sub.forward_12m_cents)))}${norm12 ? `（${esc(norm12)}）` : ""}`, true);
      }
      if (typeof sub.personal_share_ratio === "number" && sub.personal_share_ratio > 0 && sub.personal_share_ratio < 0.999) {
        add("个人分摊", `${Math.round(sub.personal_share_ratio * 100)}%`);
      }
      if (sub.commitment_end_date) add("锁定期至", esc(sub.commitment_end_date));
    } else {
      if (group?.renewal && !group.renewal.stale && !group.renewal.inactive) add("周期参考", `${esc(group.renewal.date)} · ${relDayLabel(group.renewal.daysLeft)}`);
      if (group?.renewal?.stale) add("账单状态", `最近账单期至 ${esc(group.renewal.last)}（未录新账单，待核实）`);
    }
    if (kind === "hardware") {
      const w = warrantyInfo(ann.bill_date, ann.warranty_end);
      if (w) add("保修", `${esc(ann.warranty_end)} · ${esc(w.statusLabel)}`);
      const cpd = amt ? costPerDayInfo(ann.bill_date, amt.currency, amt.amount_text) : null;
      if (cpd) add("日均成本", `${esc(cpd.perDayText)} · 已用 ${cpd.daysUsed} 天`, true);
    }
    add("授权范围", esc(ann.license_scope));
    if (ann.license_key) add("密钥", `<span class="ds-key">${esc(maskLicenseKey(ann.license_key))}</span> <button type="button" class="copy-key-pill" data-ds-copy-key>${ICO.copy} 复制</button>`, true);
    if (item.mail_account_label) {
      add("来源邮箱", `<span class="micro-pill blue">${ICO.mail} ${esc(item.mail_account_label)}</span>`, true);
    }
    if (parentCsv) {
      add("来源流水", `<button type="button" class="ds-prov-link" data-ds-open-sid="${esc(parentCsv.source_id)}">${esc(parentCsv.annotation?.vendor || parentCsv.display_name)}${prov.row_number != null ? ` · 第 ${prov.row_number} 行` : ""}</button>`);
    }
    add("备注", esc(sub?.notes || ann.notes));
    add("原件", `${esc(item.display_name)} · ${formatBytes(item.byte_length)}`);

    const baseMime = (item.media_type || "").split(";")[0].trim().toLowerCase();
    const isImg = IMAGE_PREVIEW_MIMES.has(baseMime);
    const isHeic = baseMime === "image/heic" || baseMime === "image/heif" || /\.(heic|heif)$/i.test(item.display_name || "");
    const hasRichPreview = baseMime === "application/pdf" || isImg || isHeic || baseMime === "text/html" || EMAIL_PREVIEW_MIMES.has(baseMime);
    const preview = hasRichPreview
      ? `<div class="preview-loading" style="padding:24px;text-align:center;color:var(--ink-3);font-size:13px">原件加载中…</div>`
      : `<pre class="ds-text" data-ds-text>加载中…</pre>`;

    const bills = group && group.items.length > 1
      ? `
        <section class="ds-bills">
          <div class="ds-section-title">这个订阅的账单 · ${group.items.length}</div>
          ${group.items.map((it) => {
            const p = it.period_fact?.value;
            const a = it.amount_fact?.value;
            const current = it.source_id === item.source_id;
            return `<button type="button" class="ds-bill ${current ? "current" : ""}" data-ds-open-sid="${esc(it.source_id)}" ${current ? "disabled" : ""}><span>${esc(p?.period_start ? `${p.period_start} — ${p.period_end}` : itemDate(it) || it.display_name)}</span><span class="sensitive num">${esc(a ? formatMoneyShort(a.currency, a.amount_text) : "缺少金额")}</span><span class="ds-bill-file">${current ? "当前" : esc(it.display_name)}</span></button>`;
          }).join("")}
        </section>`
      : "";

    // 仅对真正支持重新解析的导入原件显示「重新识别」（对手动记账/CSV/图片隐藏，避免 HTTP 400）
    const reextractBtn = canReextractItem(item)
      ? `<button type="button" class="btn ${item.outdated_rules ? "btn-soft" : "btn-ghost"} btn-sm" data-ds-reextract title="使用最新本地解析规则重新提取，不影响人工修改">${item.outdated_rules ? "用新规则重新识别" : "重新识别"}</button>`
      : "";

    box.innerHTML = `
      <div class="ds-hero">
        <div class="ds-amount sensitive">${amt?.amount_text ? renderEditorialMoney(amt.currency, amt.amount_text, true) : `<span style="color:var(--ink-3)">缺少金额</span>`}${equiv ? `<span class="ds-equiv num" title="按本地参考汇率折算，原件币种不变">${esc(equiv)}</span>` : ""}</div>
        <div class="ds-cycle">${esc(cycleLbl)}${(sub?.plan_name || ann.plan_name) ? ` · ${esc(sub?.plan_name || ann.plan_name)}` : ""}</div>
        <div class="ds-chips">${chips.join("")}</div>
      </div>
      ${planBannerHtml}
      ${lifecycleBarHtml}
      <div class="ds-grid">
        <dl class="ds-facts">${rows.join("")}</dl>
        <div class="ds-proof">
          <div class="preview-frame ds-preview ${isImg ? "is-image" : ""}" data-ds-preview>${preview}</div>
          <div class="ds-integrity ${item.object_intact !== false ? "ok" : "bad"}">${ICO.shield}<span>${item.object_intact !== false ? "SHA-256 校验一致，原件未改动" : "校验异常，请检查账本"}</span></div>
        </div>
      </div>
      ${bills}
      <div class="ds-actions">
        <button type="button" class="btn btn-ink btn-sm" data-ds-tab="edit">编辑</button>
        <button type="button" class="btn btn-soft btn-sm" data-ds-tab="evidence">原件与校验码</button>
        <button type="button" class="btn btn-ghost btn-sm" data-ds-dl-raw>下载原件</button>
        ${reextractBtn}
      </div>`;

    box.querySelectorAll("[data-ds-tab]").forEach((b) => b.addEventListener("click", () => switchDrawerTab(b.getAttribute("data-ds-tab"))));
    const dlRawBtn = box.querySelector("[data-ds-dl-raw]");
    if (dlRawBtn) dlRawBtn.addEventListener("click", () => downloadAuthedFile(`/api/sources/${encodeURIComponent(item.source_id)}/raw?download=1`, item.display_name));
    const reBtn = box.querySelector("[data-ds-reextract]");
    if (reBtn) reBtn.addEventListener("click", () => reextractSource(item.source_id, reBtn));
    box.querySelectorAll("[data-ds-open-sid]").forEach((b) => b.addEventListener("click", () => {
      const it = (state.workspace?.items || []).find((i) => i.source_id === b.getAttribute("data-ds-open-sid"));
      if (it) openDrawer(it);
    }));
    const keyBtn = box.querySelector("[data-ds-copy-key]");
    if (keyBtn) keyBtn.addEventListener("click", () => {
      const plate = box.querySelector(".ds-key");
      if (plate) scrambleText(plate, maskLicenseKey(ann.license_key), 620);
      copyLicenseKey(ann.vendor || item.display_name, ann.license_key, keyBtn);
    });
    if (sub?.subscription_id) {
      $("btn-ds-ask-cancel")?.addEventListener("click", () => {
        state.drawerCancelOpen = !state.drawerCancelOpen;
        renderDrawerSummary(item);
      });
      $("btn-ds-abort-cancel")?.addEventListener("click", () => {
        state.drawerCancelOpen = false;
        renderDrawerSummary(item);
      });
      $("btn-ds-confirm-cancel-end")?.addEventListener("click", () => {
        const eff = $("ds-cancel-eff-date")?.value || "";
        updateSubscriptionStatus(sub.subscription_id, "cancel_at_period_end", { cancel_effective_date: eff || undefined, auto_renew: false });
      });
      $("btn-ds-confirm-cancel-now")?.addEventListener("click", () => {
        updateSubscriptionStatus(sub.subscription_id, "cancelled", { cancel_effective_date: localTodayStr(), auto_renew: false });
      });
      $("btn-ds-pause")?.addEventListener("click", () => {
        updateSubscriptionStatus(sub.subscription_id, "paused", { auto_renew: false });
      });
      $("btn-ds-stop-now")?.addEventListener("click", () => {
        updateSubscriptionStatus(sub.subscription_id, "cancelled", { cancel_effective_date: localTodayStr(), auto_renew: false });
      });
      $("btn-ds-resume")?.addEventListener("click", () => {
        updateSubscriptionStatus(sub.subscription_id, "active", { auto_renew: true });
      });
    }

    box.dataset.previewLoadedSid = "";
    if (hasRichPreview && state.activeDrawerTab === "summary") {
      box.dataset.previewLoadedSid = item.source_id;
      loadAuthedPreviewInto(box.querySelector("[data-ds-preview]"), item);
    }
    const textBox = box.querySelector("[data-ds-text]");
    if (textBox) {
      const targetSid = item.source_id;
      api("GET", `/api/sources/${encodeURIComponent(targetSid)}/text`)
        .then((res) => { if (state.selectedSourceId === targetSid) textBox.textContent = res.text || "（无纯文本预览）"; })
        .catch(() => { if (state.selectedSourceId === targetSid) textBox.textContent = "（无法预览）"; });
    }
  }

  function syncEditPeriodSummary() {
    const ps = $("ed-period-start")?.value || "";
    const pe = $("ed-period-end")?.value || "";
    const sumEl = $("ed-period-summary");
    const clrBtn = $("btn-ed-clear-period");
    if (sumEl) {
      sumEl.textContent = state.editClearPeriod
        ? "保存后清空"
        : (ps || pe ? `${ps || "?"} — ${pe || "?"}` : "未填写");
    }
    if (clrBtn) clrBtn.classList.toggle("hidden", !(ps || pe));
  }

  function renderEditPhasesList() {
    const box = $("ed-phases-list");
    const prevEl = $("ed-phases-preview");
    if (!box) return;
    const phases = state.editPhases || [];
    if (!phases.length) {
      box.innerHTML = `<div style="font-size:12px;color:var(--ink-3)">当前为固定单价续费；若前几个月低价或有试用期，可点击右上角添加阶段。</div>`;
      if (prevEl) prevEl.classList.add("hidden");
      return;
    }
    box.innerHTML = phases.map((p, idx) => `
      <div class="ed-phase-row" data-phase-idx="${idx}">
        <select data-ph-field="phase_kind" aria-label="阶段类型">
          <option value="promo" ${p.phase_kind === "promo" ? "selected" : ""}>低价促销</option>
          <option value="trial" ${p.phase_kind === "trial" ? "selected" : ""}>免费试用</option>
          <option value="regular" ${p.phase_kind === "regular" ? "selected" : ""}>恢复原价</option>
          <option value="scheduled" ${p.phase_kind === "scheduled" ? "selected" : ""}>计划调价</option>
        </select>
        <input type="text" inputmode="decimal" data-ph-field="amount_text" value="${esc(p.amount_text || "")}" placeholder="金额如 15.00" aria-label="阶段金额">
        <input type="number" min="1" max="120" data-ph-field="cycle_count" value="${esc(p.cycle_count ?? "")}" placeholder="期数" title="维持期数（末阶段留空表示持续）" aria-label="维持期数">
        <input type="date" data-ph-field="ends_on" value="${esc(p.ends_on || "")}" title="该阶段截止日（可选）" aria-label="阶段截止日">
        <button type="button" class="ed-phase-rm" data-ph-rm="${idx}" title="删除阶段" aria-label="删除阶段">×</button>
      </div>
    `).join("");

    box.querySelectorAll("[data-ph-field]").forEach((el) => {
      const sync = () => {
        const idx = Number(el.closest("[data-phase-idx]").getAttribute("data-phase-idx"));
        const field = el.getAttribute("data-ph-field");
        if (!state.editPhases[idx]) return;
        if (field === "cycle_count") {
          const v = Number(el.value);
          state.editPhases[idx].cycle_count = v > 0 ? Math.round(v) : null;
        } else {
          state.editPhases[idx][field] = el.value;
          if (field === "phase_kind" && el.value === "trial" && !state.editPhases[idx].amount_text) {
            state.editPhases[idx].amount_text = "0.00";
            renderEditPhasesList();
            return;
          }
        }
        updateEditPhasesPreview();
      };
      el.addEventListener("input", sync);
      el.addEventListener("change", sync);
    });
    box.querySelectorAll("[data-ph-rm]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const idx = Number(btn.getAttribute("data-ph-rm"));
        state.editPhases.splice(idx, 1);
        renderEditPhasesList();
      });
    });
    updateEditPhasesPreview();
  }

  function updateEditPhasesPreview() {
    const prevEl = $("ed-phases-preview");
    if (!prevEl) return;
    const phases = state.editPhases || [];
    if (phases.length < 2) { prevEl.classList.add("hidden"); return; }
    const cyc = $("ed-cycle")?.value || "monthly";
    const spec = cycleSpecFromBillingCycle(cyc, $("ed-cadence-unit")?.value, $("ed-cadence-count")?.value) || { unit: "month", count: 1 };
    const curSub = subscriptionOfItem(state.selectedSourceId);
    const anchor = curSub?.anchor_date || $("ed-bill-date")?.value || localTodayStr();
    const cur = $("ed-currency")?.value || "CNY";
    const share = Math.max(1, Math.min(100, Number($("ed-share-pct")?.value) || 100)) / 100;
    const est = estimatePhased12Months(spec, anchor, phases, share);
    if (!est) { prevEl.classList.add("hidden"); return; }
    const p0 = phases[0], p1 = phases[1];
    const cycLbl = formatCycleLabel(cyc, spec.unit, spec.count);
    prevEl.textContent = `${PHASE_KIND_LABELS[p0.phase_kind] || "首阶段"} ${formatMoneyShort(cur, sanitizeAmountInput(p0.amount_text) || "0.00")}/${cycLbl}${est.stepDate ? ` → ${est.stepDate} 起` : " → 后续"} ${formatMoneyShort(cur, sanitizeAmountInput(p1.amount_text) || "0.00")}/${cycLbl} · 首年（含首期，共 ${est.chargeCount} 期）合计 ${formatMoneyShort(cur, centsToText(est.totalCents))}`;
    prevEl.classList.remove("hidden");
  }

  function setEditAssetKind(kind, userClicked) {
    state.editKind = kind || "general";
    document.querySelectorAll("[data-ed-kind]").forEach((b) => b.classList.toggle("active", b.getAttribute("data-ed-kind") === state.editKind));
    const curReimb = $("ed-reimburse-status").value || "none";
    $("ed-panel-license").classList.toggle("hidden", state.editKind !== "license");
    $("ed-panel-hardware").classList.toggle("hidden", state.editKind !== "hardware");
    $("ed-panel-reimb").classList.toggle("hidden", state.editKind !== "reimbursable" && curReimb === "none");
    $("ed-panel-subscription")?.classList.toggle("hidden", state.editKind !== "subscription");

    const hasPeriod = Boolean($("ed-period-start").value || $("ed-period-end").value);
    const periodDetails = $("ed-period-details");
    if (periodDetails) {
      periodDetails.classList.toggle("hidden", (state.editKind === "hardware" || state.editKind === "license") && !hasPeriod);
    }

    if (userClicked) {
      if (state.editKind === "hardware" || state.editKind === "license") $("ed-cycle").value = "one_time";
      else if (state.editKind === "subscription" && ["unknown", "one_time"].includes($("ed-cycle").value)) $("ed-cycle").value = "monthly";
      else if (state.editKind === "reimbursable" && $("ed-reimburse-status").value === "none") $("ed-reimburse-status").value = "pending";
      $("ed-custom-cadence")?.classList.toggle("hidden", $("ed-cycle").value !== "custom");
      updateEditHardwareMetrics();
      updateEditPhasesPreview();
    }
  }

  function updateEditHardwareMetrics() {
    const box = $("ed-hardware-metrics");
    if (!box) return;
    if (state.editKind !== "hardware") { box.classList.add("hidden"); return; }
    const buy = $("ed-bill-date").value, wend = $("ed-warranty-end").value, cur = $("ed-currency").value || "CNY", amt = sanitizeAmountInput($("ed-amount").value);
    const pills = [];
    const w = warrantyInfo(buy, wend);
    if (w) pills.push(`<span class="micro-pill ${w.daysLeft <= 60 ? "amber" : "iris"}">${esc(w.statusLabel)}</span>`);
    const cpd = costPerDayInfo(buy, cur, amt);
    if (cpd) pills.push(`<span class="micro-pill slate sensitive num">已用 ${cpd.daysUsed} 天 · 日均 ${esc(cpd.perDayText)}</span>`);
    if (pills.length) { box.innerHTML = pills.join(""); box.classList.remove("hidden"); }
    else box.classList.add("hidden");
  }

  function renderDrawer(item) {
    const ann = item.annotation || {};
    const amtVal = item.amount_fact ? item.amount_fact.value : null;
    const perVal = item.period_fact ? item.period_fact.value : null;
    const title = ann.vendor || item.display_name;
    const brand = brandStyleFor(title);
    const conflicts = getConflictFlags(item);
    const amountCands = getAmountCandidates(item);
    const periodCands = getPeriodCandidates(item);
    const reasonText = describeExtractionReason(item);

    $("drawer-avatar").textContent = brand.mark;
    $("drawer-avatar").style.background = brand.bg;
    $("drawer-title").textContent = title;
    $("drawer-subtitle").textContent = `${item.display_name} · ${formatBytes(item.byte_length)}`;
    $("drawer-stamp").textContent = item.object_intact !== false ? "原件完整" : "校验异常";
    $("drawer-stamp").className = `micro-pill ${item.object_intact !== false ? "green" : "rose"}`;

    const warns = [];
    if (conflicts.hasAmountConflict) warns.push("该文件包含多个不同的金额候选，可点击下方候选或核对原件后保存。");
    if (conflicts.hasPeriodConflict) warns.push("该文件包含多个不同的服务周期，请确认起止日期后保存。");
    if (isActiveCreditWarning(item)) warns.push("疑似退款单或未支付订单，系统未计入花费。");
    if (item.status_flags.needs_manual_entry) warns.push(reasonText || "尚未记录金额（常见于扫描件或截图），补填信息即可。");
    else if (reasonText && !warns.length) warns.push(reasonText);

    const warnBlocks = warns.map((w) => `<div class="warning-note">${esc(w)}</div>`);
    if (conflicts.hasAmountConflict && amountCands.length) {
      warnBlocks.push(`
        <div class="cand-box" style="margin-bottom:0">
          <span class="cand-box-lbl">一键填入候选金额</span>
          <div class="cand-chips">
            ${amountCands.map((c) => `<button type="button" class="cand-chip" data-ed-pick-amt="${esc(c.amount_text)}" data-ed-pick-cur="${esc(c.currency || "CNY")}" title="${esc(c.excerpt || "")}">采用 ${esc(formatMoneyShort(c.currency || "CNY", c.amount_text))}${c.currency ? ` <small>${esc(c.currency)}</small>` : ""}</button>`).join("")}
          </div>
        </div>
      `);
    }
    if (conflicts.hasPeriodConflict && periodCands.length) {
      warnBlocks.push(`
        <div class="cand-box" style="margin-bottom:0">
          <span class="cand-box-lbl">一键填入候选服务周期</span>
          <div class="cand-chips">
            ${periodCands.map((p) => `<button type="button" class="cand-chip" data-ed-pick-ps="${esc(p.period_start)}" data-ed-pick-pe="${esc(p.period_end)}" title="${esc(p.excerpt || "")}">采用 ${esc(p.period_start)} — ${esc(p.period_end)}</button>`).join("")}
          </div>
        </div>
      `);
    }
    const warnContainer = $("drawer-warnings");
    warnContainer.innerHTML = warnBlocks.join("");
    warnContainer.querySelectorAll("[data-ed-pick-amt]").forEach((b) => b.addEventListener("click", () => {
      const cur = b.getAttribute("data-ed-pick-cur") || "";
      if (cur && [...$("ed-currency").options].some((o) => o.value === cur)) $("ed-currency").value = cur;
      $("ed-amount").value = b.getAttribute("data-ed-pick-amt") || "";
      updateEditHardwareMetrics();
    }));
    warnContainer.querySelectorAll("[data-ed-pick-ps]").forEach((b) => b.addEventListener("click", () => {
      $("ed-period-start").value = b.getAttribute("data-ed-pick-ps") || "";
      $("ed-period-end").value = b.getAttribute("data-ed-pick-pe") || "";
      state.editClearPeriod = false;
      const details = $("ed-period-details");
      if (details) { details.classList.remove("hidden"); details.open = true; }
      syncEditPeriodSummary();
    }));

    const sub = subscriptionOfItem(item);
    const fallbackCur = (amtVal && amtVal.currency) || sub?.upcoming_currency || amountCands[0]?.currency || "CNY";
    $("ed-vendor").value = sub?.vendor || ann.vendor || "";
    $("ed-plan").value = sub?.plan_name || ann.plan_name || "";
    $("ed-account").value = sub?.account_label || ann.account_label || "";
    const effectiveCycle = sub?.billing_cycle || ann.billing_cycle || "unknown";
    $("ed-cycle").value = [...$("ed-cycle").options].some((o) => o.value === effectiveCycle) ? effectiveCycle : "unknown";
    if ($("ed-cadence-count")) $("ed-cadence-count").value = String(sub?.cadence_count || 2);
    if ($("ed-cadence-unit")) $("ed-cadence-unit").value = sub?.cadence_unit || "month";
    $("ed-custom-cadence")?.classList.toggle("hidden", $("ed-cycle").value !== "custom");
    if ([...$("ed-currency").options].some((o) => o.value === fallbackCur)) $("ed-currency").value = fallbackCur;
    $("ed-amount").value = (amtVal && amtVal.amount_text) || "";
    $("ed-category").value = sub?.category || ann.category || "";
    $("ed-bill-date").value = ann.bill_date || "";
    $("ed-period-start").value = (perVal && perVal.period_start) || "";
    $("ed-period-end").value = (perVal && perVal.period_end) || "";
    state.editClearPeriod = false;
    $("ed-notes").value = sub?.notes || ann.notes || "";
    $("ed-warranty-end").value = ann.warranty_end || "";
    $("ed-license-key").value = ann.license_key || "";
    $("ed-license-key").type = "password";
    $("btn-ed-toggle-key").textContent = "显示";
    $("ed-license-scope").value = ann.license_scope || "";
    $("ed-reimburse-status").value = ann.reimburse_status || (ann.asset_kind === "reimbursable" ? "pending" : "none");

    // 填充 1B 订阅计划字段
    const subStatus = sub?.lifecycle_status || "active";
    if ($("ed-sub-status")) $("ed-sub-status").value = subStatus;
    if ($("ed-auto-renew")) $("ed-auto-renew").value = sub?.auto_renew === false ? "0" : "1";
    if ($("ed-next-bill-date")) $("ed-next-bill-date").value = sub?.next_billing_date_override || "";
    const nextBillHintEl = $("ed-next-bill-hint");
    if (nextBillHintEl) {
      if (sub?.next_billing_date_override) {
        nextBillHintEl.textContent = `已手动指定下次扣费日（清空可恢复按周期自动推算）`;
      } else if (sub?.next_billing_date) {
        nextBillHintEl.textContent = `当前自动推算：${sub.next_billing_date}（留空则随周期自动更新）`;
      } else {
        nextBillHintEl.textContent = "留空将按付费周期与账单日自动推算";
      }
    }
    if ($("ed-cancel-date")) $("ed-cancel-date").value = sub?.cancel_effective_date || "";
    $("ed-cancel-date-wrap")?.classList.toggle("hidden", !["cancel_at_period_end", "cancelled"].includes(subStatus));
    if ($("ed-share-pct")) $("ed-share-pct").value = String(Math.round((typeof sub?.personal_share_ratio === "number" ? sub.personal_share_ratio : 1) * 100));
    if ($("ed-commit-end")) $("ed-commit-end").value = sub?.commitment_end_date || "";
    if ($("ed-is-addon")) $("ed-is-addon").checked = Boolean(item.is_addon_or_prorated);
    const rawPhases = Array.isArray(sub?.phases) ? sub.phases : [];
    const hasRichPhases = rawPhases.length > 1 || rawPhases.some((p) => p.phase_kind && p.phase_kind !== "regular");
    state.editPhases = hasRichPhases
      ? rawPhases.map((p) => ({
          phase_kind: p.phase_kind || "regular",
          amount_text: p.amount_text || "",
          currency: p.currency || fallbackCur,
          starts_on: p.starts_on || "",
          ends_on: p.ends_on || "",
          cycle_count: p.cycle_count ?? null,
        }))
      : [];
    renderEditPhasesList();

    setEditAssetKind(ann.asset_kind || "general", false);
    const hasPeriod = Boolean($("ed-period-start").value || $("ed-period-end").value);
    const periodDetails = $("ed-period-details");
    if (periodDetails) {
      if (conflicts.hasPeriodConflict) periodDetails.classList.remove("hidden");
      periodDetails.open = Boolean(hasPeriod || conflicts.hasPeriodConflict);
    }
    syncEditPeriodSummary();
    updateEditHardwareMetrics();

    $("evidence-meta").innerHTML = `
      <div><strong>文件名：</strong>${esc(item.display_name)}（${formatBytes(item.byte_length)}）</div>
      <div><strong>SHA-256：</strong><code>${esc(item.content_sha256)}</code></div>
      <div><strong>完整性：</strong>${item.object_intact !== false ? "校验一致，原件未改动" : "校验异常，请检查账本"}</div>
    `;
    $("btn-download-raw").onclick = () => downloadAuthedFile(`/api/sources/${encodeURIComponent(item.source_id)}/raw?download=1`, item.display_name);
    const reextractBtn = $("btn-reextract-source");
    if (reextractBtn) {
      reextractBtn.classList.toggle("hidden", !canReextractItem(item));
      reextractBtn.textContent = item.outdated_rules ? "用新规则重新识别" : "重新识别";
      reextractBtn.onclick = () => reextractSource(item.source_id, reextractBtn);
    }

    $("evidence-occurrences").innerHTML = `
      <div class="micro-eyebrow" style="margin:6px 0 2px">导入记录（共 ${item.occurrence_count} 次）</div>
      ${(item.occurrences || []).map((o) => `<div class="occ-row"><strong>${esc(o.display_name)}</strong> · ${formatTime(o.recorded_at)} <span class="micro-pill ${o.storage_reused ? "slate" : "green"}" style="margin-left:6px">${o.storage_reused ? "防重复用" : "首次入库"}</span></div>`).join("")}
    `;

    if (item.status_flags.is_csv_statement) renderCsvRows(item);
    renderHistoryTimeline(item);
    renderDrawerSummary(item);
  }

  async function loadEvidencePreview(sourceId) {
    const item = (state.workspace?.items || []).find((i) => i.source_id === sourceId);
    if (!item) return;
    const box = $("evidence-preview-box"), textBox = $("evidence-text-box");
    const baseMime = (item.media_type || "").split(";")[0].trim().toLowerCase();
    const isImg = IMAGE_PREVIEW_MIMES.has(baseMime);
    const isHeic = baseMime === "image/heic" || baseMime === "image/heif" || /\.(heic|heif)$/i.test(item.display_name || "");
    const hasRichPreview = baseMime === "application/pdf" || isImg || isHeic || baseMime === "text/html" || EMAIL_PREVIEW_MIMES.has(baseMime);
    box.classList.toggle("is-image", isImg);
    if (hasRichPreview) {
      box.classList.remove("hidden");
      loadAuthedPreviewInto(box, item);
    } else {
      box.classList.add("hidden");
      state.textViewActive = true;
    }
    textBox.classList.toggle("hidden", !state.textViewActive);
    $("btn-toggle-text-view").textContent = state.textViewActive ? "收起纯文本" : "查看纯文本";
    textBox.textContent = "加载中…";
    try {
      const res = await api("GET", `/api/sources/${encodeURIComponent(sourceId)}/text`);
      if (state.selectedSourceId === sourceId) {
        textBox.textContent = res.text || "（无纯文本预览）";
      }
    } catch (err) {
      if (state.selectedSourceId === sourceId) {
        textBox.textContent = `文本加载失败：${err.message}`;
      }
    }
  }

  function renderCsvRows(item) {
    const box = $("csv-rows-container");
    const q = ($("csv-search").value || "").trim().toLowerCase();
    const expenseOnly = $("chk-csv-expense-only").checked;
    const allRows = (item.candidates || []).filter((c) => c.kind === "csv_transaction").map((c) => ({ ...c.value, raw_line: c.excerpt }));

    // Truncation banner inside Drawer CSV tab
    const truncEl = $("csv-drawer-trunc-banner");
    const truncMsg = csvTruncationText(item, allRows.length);
    if (truncEl) {
      truncEl.textContent = truncMsg;
      truncEl.classList.toggle("hidden", !truncMsg);
    }

    // Default currency selector inside Drawer CSV tab when rows lack currency
    const uiState = state.csvUiState.get(item.source_id) || { q: "", expOnly: true, limit: 100, defaultCurrency: "" };
    state.csvUiState.set(item.source_id, uiState);
    const hasUnmarked = allRows.some((r) => !String(r.currency || "").trim());
    const curSel = $("csv-drawer-currency");
    if (curSel) {
      if (hasUnmarked || uiState.defaultCurrency) {
        curSel.innerHTML = renderCsvCurrencyOptionsHtml(uiState.defaultCurrency || "");
        curSel.value = uiState.defaultCurrency || "";
        curSel.classList.remove("hidden");
      } else {
        curSel.classList.add("hidden");
      }
    }

    const rows = allRows.filter((r) => {
      const dMeta = csvRowDirectionMeta(r);
      if (expenseOnly && dMeta.nonExpense) return false;
      if (q && !`${r.merchant || ""} ${r.description || ""} ${r.category || ""} ${r.payment_method || ""} ${r.status || ""} ${r.date || ""} ${r.amount_text || ""}`.toLowerCase().includes(q)) return false;
      return true;
    });
    if (!rows.length) { box.innerHTML = `<p class="folio-p">没有符合条件的流水记录。</p>`; return; }
    const limit = Number(box.dataset.csvLimit || "100");
    const visible = rows.slice(0, limit);
    const moreHtml = rows.length > limit
      ? `<div style="text-align:center;padding-top:8px"><button type="button" class="btn btn-soft btn-sm" id="btn-drawer-csv-more">加载更多（剩余 ${rows.length - limit} 条）</button></div>`
      : "";
    const allVaultItems = state.workspace?.items || [];
    box.innerHTML = visible.map((r, idx) => {
      const match = findCsvMatch(r, allVaultItems, item.source_id, uiState.defaultCurrency);
      const dMeta = csvRowDirectionMeta(r);
      let actHtml = "";
      if (match && match.kind === "exact") {
        actHtml = `<button type="button" class="csv-added-btn" data-csv-open-existing="${esc(match.item.source_id)}">${ICO.check} 已在账本</button>`;
      } else if (dMeta.nonExpense) {
        actHtml = `<span class="micro-pill ${dMeta.pill}">${esc(dMeta.label)} · 不计支出</span>`;
      } else {
        const softHint = match && match.kind === "fuzzy"
          ? `<button type="button" class="csv-soft-link" data-csv-open-existing="${esc(match.item.source_id)}" title="账本中已有同日同商户同金额记录，点击核对">疑似已有</button>`
          : "";
        actHtml = `<span class="csv-soft-row">${softHint}<button type="button" class="btn btn-soft btn-sm" data-csv-promote="${idx}">加入账本</button></span>`;
      }
      const subParts = [r.date, r.description, r.category, r.payment_method, r.status].filter(Boolean);
      return `
        <div class="csv-row">
          <div style="min-width:0">
            <strong>${esc(r.merchant || "未标注商户")} · <span class="sensitive num">${formatCsvAmountHtml(r, uiState.defaultCurrency)}</span></strong>
            <small>${esc(subParts.join(" · "))}</small>
          </div>
          ${actHtml}
        </div>
      `;
    }).join("") + moreHtml;
    box.querySelectorAll("[data-csv-open-existing]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const found = allVaultItems.find((i) => i.source_id === btn.getAttribute("data-csv-open-existing"));
        if (found) openDrawer(found);
      });
    });
    const moreBtn = $("btn-drawer-csv-more");
    if (moreBtn) {
      moreBtn.addEventListener("click", () => {
        box.dataset.csvLimit = String(limit + 150);
        renderCsvRows(item);
      });
    }
    box.querySelectorAll("[data-csv-promote]").forEach((btn) => btn.addEventListener("click", async () => {
      const r = rows[Number(btn.getAttribute("data-csv-promote"))];
      if (!r) return;
      const effectiveCur = String(r.currency || "").trim().toUpperCase() || uiState.defaultCurrency || "";
      if (!effectiveCur) {
        showToast("该流水未标注币种，请先在上方选择默认币种后再加入账本", "error");
        if (curSel && !curSel.classList.contains("hidden")) curSel.focus();
        return;
      }
      btn.disabled = true; btn.textContent = "加入中…";
      try {
        const res = await api("POST", "/api/csv/promote", {
          parent_source_id: item.source_id, row_number: r.row_number, merchant: r.merchant || "", description: r.description || "",
          date: r.date || "", currency: effectiveCur, amount_text: r.amount_text || "", direction: r.direction || "", billing_cycle: "unknown",
          category: r.category || undefined, account_label: r.account_hint || undefined, raw_line: r.raw_line || "",
        });
        showToast(res.storage_reused ? "这条流水已经加过，已跳过重复" : `已将「${r.merchant || "该笔流水"}」加入账本`, "ok");
        await refreshWorkspace();
      } catch (err) { showToast(err.message, "error"); }
      finally { btn.disabled = false; btn.textContent = "加入账本"; }
    }));
  }

  function renderHistoryTimeline(item) {
    const el = $("history-timeline");
    const blocks = [];
    for (const fact of [item.amount_fact, item.period_fact].filter(Boolean)) {
      const decs = fact.decisions || [];
      const lbl = fact.fact_type === "stated_amount_paid" ? "金额" : "服务周期";
      decs.forEach((dec, idx) => {
        const isLast = idx === decs.length - 1;
        const kLbl = { rule_adopt: "自动提取", human_record: "手动补录", human_correct: "人工修正", undo: "撤销变更" }[dec.kind] || dec.kind;
        const val = dec.new_value || {};
        const vTxt = fact.fact_type === "stated_amount_paid"
          ? (val.amount_text ? formatMoney(val.currency || "USD", val.amount_text) : "已清空")
          : (val.period_start ? `${val.period_start} — ${val.period_end}` : "已清空");
        blocks.push(`
          <div class="timeline-row">
            <div>
              <div><strong>${esc(lbl)} · ${esc(kLbl)}</strong> → <span class="sensitive num">${esc(vTxt)}</span></div>
              <div style="font-size:11.5px;color:var(--ink-3)">版本 #${idx + 1} · ${formatTime(dec.recorded_at)}</div>
            </div>
            ${isLast && dec.kind !== "rule_adopt" ? `<button type="button" class="btn btn-soft btn-sm" data-undo-dec="${esc(dec.decision_id)}" data-undo-rev="${fact.revision}">撤销</button>` : ""}
          </div>
        `);
      });
    }
    el.innerHTML = blocks.length ? blocks.join("") : `<p class="folio-p">暂无金额或周期修订记录。</p>`;
    el.querySelectorAll("[data-undo-dec]").forEach((btn) => btn.addEventListener("click", async () => {
      btn.disabled = true;
      try {
        const snap = await api("POST", "/api/facts/undo", { decision_id: btn.getAttribute("data-undo-dec"), expected_revision: Number(btn.getAttribute("data-undo-rev")), today: localTodayStr() });
        state.workspace = snap; renderWorkspace();
        const ref = (snap.items || []).find((i) => i.source_id === state.selectedSourceId);
        if (ref) renderDrawer(ref);
        showToast("已撤销上一步修改", "ok");
      } catch (err) {
        showToast(err.message, "error");
        btn.disabled = false;
      }
    }));
  }

