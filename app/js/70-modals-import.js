  // --- Spotlight Command Palette ---
  function openCmdPalette() {
    if (!state.workspace) return;
    state.cmdReturnFocus = document.activeElement;
    state.cmdOpen = true; state.cmdIndex = 0;
    $("modal-cmd").classList.remove("hidden");
    $("cmd-input").value = "";
    renderCmdList("");
    $("cmd-input").focus();
  }
  function closeCmdPalette() {
    state.cmdOpen = false;
    $("modal-cmd").classList.add("hidden");
    const ret = state.cmdReturnFocus;
    state.cmdReturnFocus = null;
    if (ret && ret.isConnected) try { ret.focus(); } catch (_) {}
  }

  function renderCmdList(query) {
    const q = query.trim().toLowerCase();
    const acts = [
      { ico: ICO.plus, label: "记一笔", sub: "订阅、买断、硬件或报销", run: () => openManualModal() },
      { ico: ICO.download, label: "导入本地文件", sub: "PDF、HTML / EML、CSV / XLSX 或截图", run: () => $("file-picker-input").click() },
      { ico: ICO.fx, label: "本地汇率与单币种设置", sub: "自定义离线参考汇率或切换目标币种", run: () => openFxModal() },
      { ico: ICO.key, label: "查看买断与密钥", sub: "查看和复制软件密钥", run: () => navigateTo("assets", "license") },
      { ico: ICO.laptop, label: "查看硬件保修", sub: "保修剩余天数和日均成本", run: () => navigateTo("assets", "hardware") },
      { ico: ICO.receipt, label: "查看报销记录", sub: "查看并更新报销进度", run: () => navigateTo("assets", "reimbursable") },
      { ico: ICO.calendar, label: "打开日历", sub: "账单日、预计续费和保修截止", run: () => navigateTo("calendar") },
      { ico: ICO.chart, label: "打开统计", sub: "分类占比、商家汇总和试算", run: () => navigateTo("insights") },
      ...(state.mailSyncSupported !== false ? [{ ico: ICO.mail, label: "邮箱同步（Gmail / IMAP）", sub: "本机只读直连拉取账单邮件与 PDF 发票", run: () => navigateTo("mail") }] : []),
      { ico: ICO.bolt, label: "打开待整理", sub: "对照原件补充信息", run: () => navigateTo("triage") },
      { ico: ICO.download, label: "导出 Excel 表格 (.csv)", sub: "包含分类、保修与报销状态", run: () => downloadAuthedFile("/api/export/csv", "subvault-ledger.csv") },
      { ico: ICO.sun, label: "切换外观", sub: "浅色 / 暖白 / 深色", run: () => cycleTheme() },
      { ico: ICO.eye, label: "隐藏或显示金额", sub: "快捷键 P", run: () => togglePrivacy() },
    ];
    if ((state.workspace?.vault?.demo_count || 0) > 0) {
      acts.push({ ico: ICO.trash, label: "清除示例数据", sub: "仅删除示例，保留真实账单", run: () => $("btn-clear-demo-pack").click() });
    }
    acts.push(
      { ico: ICO.lock, label: "锁定账本", sub: "返回解锁界面", run: () => $("btn-lock-vault").click() },
      { ico: ICO.party, label: "撒个花", sub: "没什么理由，就是想庆祝一下", egg: ["撒花", "庆祝", "party", "confetti", "🎉"], run: () => launchConfetti() },
      { ico: ICO.party, label: "下一场金币雨", sub: "看看钱都去哪儿了", egg: ["金币", "下雨", "coin", "money", "rain"], run: () => launchConfetti({ coins: true, count: 70 }) },
    );

    const assets = (state.workspace?.items || []).map((it) => {
      const ann = it.annotation || {};
      const amt = it.amount_fact?.value;
      return {
        ico: ICO.receipt,
        label: ann.vendor || it.display_name,
        sub: [ann.plan_name, amt ? formatMoney(amt.currency, amt.amount_text) : "缺少金额", ann.account_label].filter(Boolean).join(" · "),
        run: () => openDrawer(it),
      };
    });

    const filtered = [...acts, ...assets].filter((a) => {
      if (a.egg) return Boolean(q) && a.egg.some((k) => k.startsWith(q) || q.includes(k));
      return !q || a.label.toLowerCase().includes(q) || a.sub.toLowerCase().includes(q);
    });
    state.cmdActions = filtered.slice(0, 14);
    state.cmdIndex = Math.min(state.cmdIndex, Math.max(0, state.cmdActions.length - 1));

    const el = $("cmd-list");
    if (!state.cmdActions.length) { el.innerHTML = `<div style="padding:20px;text-align:center;color:var(--ink-3)">没有匹配的结果</div>`; return; }
    el.innerHTML = state.cmdActions.map((a, idx) => `
      <button type="button" class="cmd-item ${idx === state.cmdIndex ? "selected" : ""}" data-cmd-idx="${idx}">
        <span class="cmd-item-l"><span style="color:var(--ink-3);display:inline-flex">${a.ico}</span><span>${esc(a.label)}</span></span>
        <span class="cmd-item-sub">${esc(a.sub)}</span>
      </button>
    `).join("");
    el.querySelectorAll("[data-cmd-idx]").forEach((btn) => btn.addEventListener("click", () => {
      const act = state.cmdActions[Number(btn.getAttribute("data-cmd-idx"))];
      closeCmdPalette(); if (act) act.run();
    }));
    const selEl = el.querySelector(".cmd-item.selected");
    if (selEl) selEl.scrollIntoView({ block: "nearest" });
  }

  // --- Manual Entry Modal (1B Cadence, Auto-Derived Next Date & Progressive Promo/Trial) ---
  function getManualCadenceSpec() {
    if (state.manualCycle === "custom") {
      return {
        unit: $("man-cadence-unit")?.value || "month",
        count: Math.max(1, Math.round(Number($("man-cadence-count")?.value) || 1)),
      };
    }
    return cycleSpecFromBillingCycle(state.manualCycle);
  }

  function updateManualNextDatePreview() {
    const hint = $("man-next-preview");
    if (!hint) return;
    if (state.manualKind !== "subscription") {
      hint.textContent = "";
      return;
    }
    const spec = getManualCadenceSpec();
    const overrideNext = $("man-next-bill-date")?.value || "";
    const billDate = $("man-bill-date")?.value || localTodayStr();
    const nextDate = overrideNext || (spec && billDate ? shiftCadence(billDate, spec.unit, spec.count, 1) : "");
    if (!nextDate) {
      hint.textContent = "";
      return;
    }
    const dLeft = localCalendarDaysDiff(nextDate);
    const lead = state.manualAutoRenew ? "预计下次扣费" : "本期覆盖至";
    hint.textContent = `${lead}：${nextDate}${dLeft !== null ? `（${relDayLabel(dLeft)}）` : ""} · 无需手动填结束日`;

    // 同步高级摘要
    const advSum = $("man-adv-summary");
    if (advSum) {
      const sharePct = Math.max(1, Math.min(100, Math.round(Number($("man-share-pct")?.value) || 100)));
      const parts = [];
      if (sharePct < 100) parts.push(`分摊 ${sharePct}%`);
      if ($("man-commit-end")?.value) parts.push(`锁定期至 ${$("man-commit-end").value}`);
      if (overrideNext) parts.push(`下次 ${overrideNext}`);
      advSum.textContent = parts.length ? parts.join(" · ") : "默认全额";
    }
  }

  function buildManualPhasesPayload() {
    if (state.manualKind !== "subscription" || !state.manualPromoEnabled) return null;
    const cur = $("man-currency")?.value || "CNY";
    const billDate = $("man-bill-date")?.value || localTodayStr();
    const promoAmt = state.manualPromoKind === "trial"
      ? (sanitizeAmountInput($("man-amount")?.value) || "0.00")
      : (sanitizeAmountInput($("man-amount")?.value) || "0.00");
    const regAmt = sanitizeAmountInput($("man-promo-regular")?.value || "");
    if (!regAmt) return null;
    const spec = getManualCadenceSpec() || { unit: "month", count: 1 };
    const p1 = {
      phase_kind: state.manualPromoKind,
      amount_text: promoAmt,
      currency: cur,
      starts_on: billDate,
    };
    let stepStart = "";
    if (state.manualPromoDurMode === "date") {
      const endD = $("man-promo-end-date")?.value || "";
      if (endD) {
        p1.ends_on = endD;
        stepStart = addDaysIso(endD, 1);
      }
    } else {
      const cycN = Math.max(1, Math.round(Number($("man-promo-cycles")?.value) || 3));
      p1.cycle_count = cycN;
      stepStart = shiftCadence(billDate, spec.unit, spec.count, cycN);
    }
    const p2 = {
      phase_kind: "regular",
      amount_text: regAmt,
      currency: cur,
      ...(stepStart ? { starts_on: stepStart } : {}),
    };
    return [p1, p2];
  }

  function updateManualPromoPreview() {
    const el = $("man-promo-preview");
    if (!el) return;
    if (state.manualKind !== "subscription" || !state.manualPromoEnabled) {
      el.textContent = "";
      return;
    }
    const cur = $("man-currency")?.value || "CNY";
    const billDate = $("man-bill-date")?.value || localTodayStr();
    const spec = getManualCadenceSpec() || { unit: "month", count: 1 };
    const cycLbl = formatCycleLabel(state.manualCycle, spec.unit, spec.count);
    const share = Math.max(1, Math.min(100, Number($("man-share-pct")?.value) || 100)) / 100;
    const phases = buildManualPhasesPayload();
    if (!phases) {
      el.textContent = "填写「恢复后原价」后，这里会实时展示首年合计与涨价日期。";
      return;
    }
    const est = estimatePhased12Months(spec, billDate, phases, share);
    const p0 = phases[0], p1 = phases[1];
    const head = state.manualPromoKind === "trial"
      ? `试用期 ${formatMoneyShort(cur, p0.amount_text)}`
      : (p0.cycle_count ? `前 ${p0.cycle_count} 期 ${formatMoneyShort(cur, p0.amount_text)}/${cycLbl}` : `优惠期 ${formatMoneyShort(cur, p0.amount_text)}/${cycLbl}`);
    const stepStr = est?.stepDate ? `${est.stepDate} 起恢复 ${formatMoneyShort(cur, p1.amount_text)}/${cycLbl}` : `期满恢复 ${formatMoneyShort(cur, p1.amount_text)}/${cycLbl}`;
    const yrStr = est ? ` · 首年（含首期，共 ${est.chargeCount} 期）合计 ${formatMoneyShort(cur, centsToText(est.totalCents))}` : "";
    el.textContent = `${head} → ${stepStr}${yrStr}`;
  }

  function setManualAssetKind(kind) {
    state.manualKind = kind || "subscription";
    const isSub = state.manualKind === "subscription";
    document.querySelectorAll("[data-man-kind]").forEach((b) => b.classList.toggle("active", b.getAttribute("data-man-kind") === state.manualKind));
    $("man-panel-license").classList.toggle("hidden", state.manualKind !== "license");
    $("man-panel-hardware").classList.toggle("hidden", state.manualKind !== "hardware");
    $("man-panel-reimb").classList.toggle("hidden", state.manualKind !== "reimbursable");
    $("man-cycle-row").classList.toggle("hidden", state.manualKind === "hardware" || state.manualKind === "license");
    document.querySelectorAll("[data-sub-only]").forEach((el) => el.classList.toggle("hidden", !isSub));
    document.querySelectorAll("[data-nonsub-only]").forEach((el) => el.classList.toggle("hidden", isSub));
    $("man-sub-controls")?.classList.toggle("hidden", !isSub);
    $("man-adv-details")?.classList.toggle("hidden", !isSub);
    $("man-promo-panel")?.classList.toggle("hidden", !(isSub && state.manualPromoEnabled));

    if (state.manualKind === "hardware" || state.manualKind === "license") state.manualCycle = "one_time";
    else if (isSub && state.manualCycle === "one_time") state.manualCycle = "monthly";
    else if (!isSub && ["semi_annual", "biennial", "custom"].includes(state.manualCycle)) state.manualCycle = "one_time";
    $("man-custom-cadence")?.classList.toggle("hidden", !(isSub && state.manualCycle === "custom"));
    document.querySelectorAll("[data-man-cycle]").forEach((x) => x.classList.toggle("active", x.getAttribute("data-man-cycle") === state.manualCycle));
    updateManualNextDatePreview();
    updateManualPromoPreview();
  }

  function openManualModal(prefillDate) {
    state.modalReturnFocus = document.activeElement;
    $("modal-manual").classList.remove("hidden");
    $("man-vendor").value = ""; $("man-plan").value = ""; $("man-amount").value = ""; $("man-notes").value = "";
    $("man-account").value = "个人"; $("man-category").value = "";
    document.querySelectorAll("[data-man-acc]").forEach((x) => x.classList.toggle("active", x.getAttribute("data-man-acc") === "个人"));
    $("man-license-key").value = ""; $("man-license-key").type = "password"; $("btn-man-toggle-key").textContent = "显示";
    $("man-license-scope").value = ""; $("man-warranty-end").value = ""; $("man-reimburse-status").value = "pending";

    // 重置 1B 订阅扩展状态
    state.manualAutoRenew = true;
    state.manualPromoEnabled = false;
    state.manualPromoKind = "promo";
    state.manualPromoDurMode = "cycles";
    document.querySelectorAll("[data-man-autorenew]").forEach((b) => b.classList.toggle("active", b.getAttribute("data-man-autorenew") === "1"));
    if ($("man-promo-toggle")) $("man-promo-toggle").checked = false;
    document.querySelectorAll("[data-man-promo-kind]").forEach((b) => b.classList.toggle("active", b.getAttribute("data-man-promo-kind") === "promo"));
    document.querySelectorAll("[data-man-promo-dur]").forEach((b) => b.classList.toggle("active", b.getAttribute("data-man-promo-dur") === "cycles"));
    $("man-promo-cycles-wrap")?.classList.remove("hidden");
    $("man-promo-end-wrap")?.classList.add("hidden");
    if ($("man-promo-cycles")) $("man-promo-cycles").value = "3";
    if ($("man-promo-end-date")) $("man-promo-end-date").value = "";
    if ($("man-promo-regular")) $("man-promo-regular").value = "";
    if ($("man-cadence-count")) $("man-cadence-count").value = "2";
    if ($("man-cadence-unit")) $("man-cadence-unit").value = "month";
    if ($("man-share-pct")) $("man-share-pct").value = "100";
    if ($("man-commit-end")) $("man-commit-end").value = "";
    if ($("man-next-bill-date")) $("man-next-bill-date").value = "";
    if ($("man-adv-details")) $("man-adv-details").open = false;

    const defCur = effectiveBaseCurrency(state.workspace) || "CNY";
    if ([...$("man-currency").options].some((o) => o.value === defCur)) $("man-currency").value = defCur;
    $("man-bill-date").value = (typeof prefillDate === "string" && /^\d{4}-\d{2}-\d{2}$/.test(prefillDate)) ? prefillDate : localTodayStr();
    setManualAssetKind("subscription");
    $("man-vendor").focus();
  }
  function closeManualModal() {
    $("modal-manual").classList.add("hidden");
    const ret = state.modalReturnFocus;
    state.modalReturnFocus = null;
    if (ret && ret.isConnected) try { ret.focus(); } catch (_) {}
  }

  // --- Upload, Drop Hygiene & Batch Import Queue ---
  const IGNORED_DROP_NAMES = new Set([".ds_store", "thumbs.db", "desktop.ini", "icon\r"]);
  const IGNORED_TEMP_EXTS = new Set(["tmp", "crdownload", "part", "download", "swp", "swo", "bak", "lock", "lnk"]);

  function isHiddenOrIgnoredDir(seg) {
    if (!seg) return false;
    const low = seg.toLowerCase();
    return low.startsWith(".") || low === "__macosx";
  }

  function isSystemOrTempFile(name) {
    const base = String(name || "").trim();
    const low = base.toLowerCase();
    if (!low) return true;
    if (IGNORED_DROP_NAMES.has(low)) return true;
    if (low.startsWith("._") || low.startsWith("~$") || low.startsWith(".~")) return true;
    const dot = low.lastIndexOf(".");
    if (dot > 0 && IGNORED_TEMP_EXTS.has(low.slice(dot + 1))) return true;
    return false;
  }

  function fileExtLower(name) {
    const base = String(name || "").trim();
    const dot = base.lastIndexOf(".");
    return dot > 0 ? base.slice(dot + 1).toLowerCase() : "";
  }

  function filterImportEntries(entries, preSkipped) {
    const normalized = (entries || []).filter((e) => e && e.file).map((e) => {
      const rel = String(e.relPath || e.file.webkitRelativePath || e.file.name || "")
        .replace(/\\/g, "/")
        .replace(/^\/+/, "");
      return { file: e.file, relPath: rel || e.file.name };
    });

    // Identify browser Ctrl+S companion asset folders (`<stem>_files/` when sibling `<stem>.html`/`.htm` exists)
    const htmlStemsByParent = new Map();
    for (const item of normalized) {
      const parts = item.relPath.split("/").filter(Boolean);
      if (!parts.length) continue;
      const fname = parts[parts.length - 1];
      const ext = fileExtLower(fname);
      if (ext === "html" || ext === "htm") {
        const parent = parts.slice(0, -1).join("/").toLowerCase();
        const stem = fname.slice(0, fname.lastIndexOf(".")).toLowerCase();
        if (!htmlStemsByParent.has(parent)) htmlStemsByParent.set(parent, new Set());
        htmlStemsByParent.get(parent).add(stem);
      }
    }

    const valid = [];
    let skippedCompanion = preSkipped?.skippedCompanion || 0;
    let skippedSystem = preSkipped?.skippedSystem || 0;
    const skippedUnsupported = [];

    for (const item of normalized) {
      const parts = item.relPath.split("/").filter(Boolean);
      const dirs = parts.slice(0, -1);
      const fname = parts[parts.length - 1] || item.file.name || "";

      // Check companion *_files folder along ancestor path
      let inCompanionDir = false;
      for (let i = 0; i < dirs.length; i++) {
        const seg = dirs[i];
        const segLow = seg.toLowerCase();
        if (segLow.endsWith("_files")) {
          const parent = dirs.slice(0, i).join("/").toLowerCase();
          const stem = segLow.slice(0, -6);
          const stems = htmlStemsByParent.get(parent);
          if ((stems && stems.has(stem)) || segLow === "_files") {
            inCompanionDir = true;
            break;
          }
        }
      }
      if (inCompanionDir) {
        skippedCompanion += 1;
        continue;
      }

      if (dirs.some(isHiddenOrIgnoredDir) || isSystemOrTempFile(fname) || item.file.size === 0) {
        skippedSystem += 1;
        continue;
      }

      const ext = fileExtLower(fname);
      if (!ext || !SUPPORTED_IMPORT_EXTS.has(ext)) {
        skippedUnsupported.push({ name: item.relPath, ext });
        continue;
      }

      valid.push(item.file);
    }

    return { valid, skippedCompanion, skippedSystem, skippedUnsupported };
  }

  function renderImportSummaryBanner(summary) {
    const el = $("import-summary-banner");
    if (!el) return;
    state.importSummary = summary || null;
    if (!summary) {
      el.classList.add("hidden");
      el.innerHTML = "";
      return;
    }

    const pills = [];
    if (summary.autoCount > 0) pills.push(`<span class="micro-pill green">自动识别 ${summary.autoCount}</span>`);
    if (summary.triageCount > 0) pills.push(`<span class="micro-pill amber">待整理 ${summary.triageCount}</span>`);
    if (summary.csvCount > 0) pills.push(`<span class="micro-pill blue">流水 ${summary.csvCount}</span>`);
    if (summary.reusedCount > 0) pills.push(`<span class="micro-pill slate">重复跳过 ${summary.reusedCount}</span>`);
    const totalSkippedOther = (summary.skippedUnsupported?.length || 0)
      + (summary.skippedCompanion || 0)
      + (summary.skippedSystem || 0)
      + (summary.archiveSkippedCount || 0);
    if (totalSkippedOther > 0) {
      const tipParts = [];
      if (summary.skippedUnsupported?.length) tipParts.push(`不支持格式 ${summary.skippedUnsupported.length}`);
      if (summary.skippedCompanion) tipParts.push(`网页伴生资源目录 ${summary.skippedCompanion}`);
      if (summary.skippedSystem) tipParts.push(`系统/临时/空文件 ${summary.skippedSystem}`);
      if (summary.archiveSkippedCount) tipParts.push(`压缩包内超出单次上限 ${summary.archiveSkippedCount}`);
      pills.push(`<span class="micro-pill slate" title="${esc(tipParts.join(" · "))}">已略过无关/不支持文件 ${totalSkippedOther}</span>`);
    }
    if (summary.failed?.length > 0) pills.push(`<span class="micro-pill rose">失败 ${summary.failed.length}</span>`);
    if (summary.cancelled) pills.push(`<span class="micro-pill amber">已取消${summary.remainingOnCancel ? `（剩余 ${summary.remainingOnCancel} 份未处理）` : ""}</span>`);

    const actions = [];
    if (summary.triageCount > 0) {
      actions.push(`<button type="button" class="btn btn-ink btn-sm" id="btn-isum-triage">去待整理 (${summary.triageCount})</button>`);
    }
    if (summary.csvCount > 0) {
      actions.push(`<button type="button" class="btn btn-soft btn-sm" id="btn-isum-csv">查看流水</button>`);
    }
    if (summary.outdatedReusedIds?.length > 0 && state.reextractSupported !== false) {
      actions.push(`<button type="button" class="btn btn-soft btn-sm" id="btn-isum-reextract">用新规则重新识别 (${summary.outdatedReusedIds.length})</button>`);
    }

    const detailItems = [];
    for (const f of summary.failed || []) {
      detailItems.push(`<li class="err"><strong>${esc(f.name)}</strong>：${esc(f.message)}</li>`);
    }
    for (const s of (summary.skippedUnsupported || []).slice(0, 40)) {
      detailItems.push(`<li>已略过不支持文件：${esc(s.name)}</li>`);
    }
    if ((summary.skippedUnsupported || []).length > 40) {
      detailItems.push(`<li>… 以及另外 ${summary.skippedUnsupported.length - 40} 个不支持文件</li>`);
    }
    if (summary.skippedCompanion > 0) {
      detailItems.push(`<li>已自动跳过网页伴生资源目录（<code>*_files/</code>）内 ${summary.skippedCompanion} 项资源</li>`);
    }
    if (summary.skippedSystem > 0) {
      detailItems.push(`<li>已自动跳过系统隐藏 / 临时 / 0 字节文件 ${summary.skippedSystem} 项</li>`);
    }
    if (summary.archiveSkippedCount > 0) {
      detailItems.push(`<li>压缩包内单次最多解包 50 份账单，已略过超出上限的 ${summary.archiveSkippedCount} 份，可解压后分批拖入</li>`);
    }

    el.innerHTML = `
      <div class="isum-main">
        <div class="isum-left">
          <span class="isum-title">${summary.cancelled ? "批量导入已取消" : "导入结果摘要"}</span>
          ${pills.join("")}
        </div>
        <div class="isum-actions">
          ${actions.join("")}
          <button type="button" class="close-btn" id="btn-isum-close" aria-label="关闭导入结果摘要">
            <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M18 6 6 18M6 6l12 12"/></svg>
          </button>
        </div>
      </div>
      ${detailItems.length ? `
        <details class="isum-details" ${summary.failed?.length ? "open" : ""}>
          <summary>查看明细（${summary.failed?.length ? `失败 ${summary.failed.length} 项` : `已略过 ${totalSkippedOther} 项`}）</summary>
          <ul class="isum-list">${detailItems.join("")}</ul>
        </details>
      ` : ""}
    `;
    el.classList.remove("hidden");

    $("btn-isum-close")?.addEventListener("click", () => renderImportSummaryBanner(null));
    $("btn-isum-triage")?.addEventListener("click", () => navigateTo("triage"));
    $("btn-isum-csv")?.addEventListener("click", () => navigateTo("assets", "csv"));
    $("btn-isum-reextract")?.addEventListener("click", async (e) => {
      const btn = e.currentTarget;
      btn.disabled = true; btn.textContent = "重新识别中…";
      let okN = 0;
      for (const sid of summary.outdatedReusedIds || []) {
        try {
          await api("POST", "/api/sources/reextract", { source_id: sid });
          okN += 1;
        } catch (err) {
          if (err.status === 404) { state.reextractSupported = false; break; }
        }
      }
      await refreshWorkspace();
      renderImportSummaryBanner(null);
      showToast(okN > 0 ? `已按最新规则重新识别 ${okN} 份文件` : "当前后端暂不支持重新识别", okN > 0 ? "ok" : "info");
    });
  }

  function enqueueImportBatch(entries, origin, preSkipped) {
    const filtered = filterImportEntries(entries, preSkipped);
    const totalSkipped = filtered.skippedCompanion + filtered.skippedSystem + filtered.skippedUnsupported.length;
    if (!filtered.valid.length) {
      if (totalSkipped > 0) {
        renderImportSummaryBanner({
          autoCount: 0, triageCount: 0, csvCount: 0, reusedCount: 0,
          skippedCompanion: filtered.skippedCompanion,
          skippedSystem: filtered.skippedSystem,
          skippedUnsupported: filtered.skippedUnsupported,
          archiveSkippedCount: 0,
          failed: [], outdatedReusedIds: [], cancelled: false, remainingOnCancel: 0,
        });
        showToast(`已略过 ${totalSkipped} 份无关或不支持的文件，未污染账本`, "info");
      }
      return;
    }
    if (state.importBusy) {
      state.importQueue.push({ filtered, origin });
      showToast(`正在导入当前批次，已将新拖入的 ${filtered.valid.length} 份文件加入队列`, "info");
      return;
    }
    runImportBatch(filtered, origin);
  }

  async function runImportBatch(filtered, origin) {
    state.importBusy = true;
    state.importCancelled = false;
    state.importAbortCtrl = new AbortController();
    const { valid, skippedCompanion, skippedSystem, skippedUnsupported } = filtered;

    const from = origin || state.importOrigin || importOriginFor($("btn-import-files"));
    state.importOrigin = null;
    if (from) flyPapersInto(from.x, from.y, valid);
    const prevIds = itemIdSet();
    const prog = $("import-progress");
    prog.classList.remove("hidden");

    const batchId = `b_${Date.now().toString(36)}`;
    let reusedCount = 0;
    let archiveSkippedCount = 0;
    let remainingOnCancel = 0;
    const importedSourceIds = new Set();
    const outdatedReusedSet = new Set();
    const failed = [];

    const paintProgress = (idx, fname) => {
      const pct = Math.round(((idx + 0.5) / valid.length) * 100);
      prog.innerHTML = `<span class="ip-bar" style="width:${pct}%"></span><span class="ip-text">导入中 ${idx + 1}/${valid.length} · ${esc(fname)}</span><button type="button" class="ip-cancel" id="btn-import-cancel" aria-label="取消导入">取消</button>`;
      $("btn-import-cancel")?.addEventListener("click", () => {
        state.importCancelled = true;
        state.importQueue = [];
        state.importAbortCtrl?.abort();
      });
    };

    try {
      for (let i = 0; i < valid.length; i++) {
        if (state.importCancelled) {
          remainingOnCancel = valid.length - i;
          break;
        }
        const f = valid[i];
        paintProgress(i, f.name);
        if (f.size > 8 * 1024 * 1024) {
          failed.push({ name: f.name, message: "单个文件不能超过 8 MiB" });
          continue;
        }
        try {
          const buf = await f.arrayBuffer();
          if (state.importCancelled) {
            remainingOnCancel = valid.length - i;
            break;
          }
          const res = await api(
            "POST",
            "/api/import",
            { filename: f.name, content_base64: arrayBufferToBase64(buf), batch_id: batchId },
            { signal: state.importAbortCtrl.signal },
          );
          if (res.is_archive) {
            reusedCount += Number(res.reused_count || 0);
            archiveSkippedCount += Number(res.skipped_count || 0);
            const entries = Array.isArray(res.entries) ? res.entries : [];
            let recordedArchiveFailures = 0;
            for (const entry of entries) {
              if (!entry) continue;
              if (entry.ok === false) {
                recordedArchiveFailures += 1;
                failed.push({
                  name: `${f.name} / ${entry.filename || "压缩包条目"}`,
                  message: entry.message || entry.error || "导入失败",
                });
              } else {
                const sid = entry.source_id || entry.result?.source_id;
                if (entry.reused) {
                  if (entry.outdated_rules && sid) outdatedReusedSet.add(sid);
                } else if (sid) {
                  importedSourceIds.add(sid);
                }
              }
            }
            const extraFailed = Number(res.failed_count || 0) - recordedArchiveFailures;
            if (extraFailed > 0) {
              failed.push({ name: f.name, message: `压缩包内另有 ${extraFailed} 份文件导入失败` });
            }
          } else if (res.reused) {
            reusedCount += 1;
            const sid = res.source_id || res.result?.source_id;
            if (res.outdated_rules && sid) outdatedReusedSet.add(sid);
          } else {
            const sid = res.source_id || res.result?.source_id;
            if (sid) importedSourceIds.add(sid);
          }
        } catch (err) {
          if (err?.name === "AbortError" || state.importCancelled) {
            state.importCancelled = true;
            remainingOnCancel = valid.length - i;
            break;
          }
          failed.push({ name: f.name, message: err.message || "导入失败" });
        }
      }
    } finally {
      prog.classList.add("hidden");
      prog.innerHTML = "";
      state.importAbortCtrl = null;
      state.importBusy = false;
    }

    await refreshWorkspace();
    highlightNewItems(prevIds);

    const newItems = (state.workspace?.items || []).filter((it) => !prevIds.has(it.source_id) || importedSourceIds.has(it.source_id));
    let autoCount = 0, triageCount = 0, csvCount = 0;
    for (const it of newItems) {
      const f = it.status_flags || {};
      const conflicts = getConflictFlags(it);
      if (f.is_csv_statement) csvCount += 1;
      else if (f.needs_manual_entry || conflicts.hasAnyConflict) triageCount += 1;
      else autoCount += 1;
    }

    const totalAdded = autoCount + triageCount + csvCount;
    const summary = {
      autoCount, triageCount, csvCount, reusedCount,
      skippedCompanion, skippedSystem, skippedUnsupported, archiveSkippedCount,
      failed, outdatedReusedIds: [...outdatedReusedSet],
      cancelled: state.importCancelled,
      remainingOnCancel,
    };
    renderImportSummaryBanner(summary);

    const parts = [];
    if (totalAdded) parts.push(`已导入 ${totalAdded} 份`);
    if (reusedCount) parts.push(`重复跳过 ${reusedCount} 份`);
    if (failed.length) parts.push(`失败 ${failed.length} 份`);
    if (state.importCancelled) parts.push("已取消剩余导入");
    showToast(parts.join("，") || "导入完成", failed.length && !totalAdded ? "error" : "ok");

    if (!state.importCancelled && state.importQueue.length > 0) {
      const next = state.importQueue.shift();
      runImportBatch(next.filtered, next.origin);
    }
  }

  async function importFileList(files, origin) {
    const entries = Array.from(files || []).filter(Boolean).map((f) => ({
      file: f,
      relPath: f.webkitRelativePath || f.name,
    }));
    enqueueImportBatch(entries, origin, null);
  }

  async function collectDroppedFiles(dt) {
    const entries = [];
    let skippedCompanion = 0;
    let skippedSystem = 0;
    const items = dt?.items ? Array.from(dt.items) : [];
    const hasEntryApi = items.some((it) => typeof it.webkitGetAsEntry === "function");
    if (!hasEntryApi) {
      return {
        entries: Array.from(dt?.files || []).map((f) => ({ file: f, relPath: f.webkitRelativePath || f.name })),
        skippedCompanion: 0,
        skippedSystem: 0,
      };
    }
    // Snapshot every FileSystemEntry synchronously BEFORE the first await (Chromium clears DataTransferItemList after async yield).
    const rootEntries = items
      .map((it) => {
        try { return typeof it.webkitGetAsEntry === "function" ? it.webkitGetAsEntry() : null; }
        catch (_) { return null; }
      })
      .filter(Boolean);
    if (!rootEntries.length) {
      return {
        entries: Array.from(dt?.files || []).map((f) => ({ file: f, relPath: f.webkitRelativePath || f.name })),
        skippedCompanion: 0,
        skippedSystem: 0,
      };
    }

    async function readDirChildren(dirEntry) {
      const children = [];
      const reader = dirEntry.createReader();
      while (true) {
        const batch = await new Promise((r) => reader.readEntries(r, () => r([])));
        if (!batch.length) break;
        children.push(...batch);
      }
      return children;
    }

    async function walkList(entryList, prefix) {
      const htmlStems = new Set();
      for (const e of entryList) {
        if (e?.isFile) {
          const ext = fileExtLower(e.name);
          if (ext === "html" || ext === "htm") {
            htmlStems.add(e.name.slice(0, e.name.lastIndexOf(".")).toLowerCase());
          }
        }
      }
      for (const entry of entryList) {
        if (!entry) continue;
        const rel = prefix ? `${prefix}/${entry.name}` : entry.name;
        if (entry.isDirectory) {
          if (isHiddenOrIgnoredDir(entry.name)) {
            skippedSystem += 1;
            continue;
          }
          const low = entry.name.toLowerCase();
          if (low.endsWith("_files") && (htmlStems.has(low.slice(0, -6)) || low === "_files")) {
            skippedCompanion += 1;
            continue;
          }
          const children = await readDirChildren(entry);
          await walkList(children, rel);
        } else if (entry.isFile) {
          if (isSystemOrTempFile(entry.name)) {
            skippedSystem += 1;
            continue;
          }
          const f = await new Promise((r) => entry.file(r, () => r(null)));
          if (f) entries.push({ file: f, relPath: rel });
        }
      }
    }

    await walkList(rootEntries, "");
    return { entries, skippedCompanion, skippedSystem };
  }

  function openRecoveryModal(recoveryKey, onDone) {
    state.pendingRecoveryKey = recoveryKey;
    $("modal-recovery-key").textContent = recoveryKey;
    $("chk-recovery-saved").checked = false;
    $("btn-confirm-recovery").disabled = true;
    $("modal-recovery").classList.remove("hidden");
    scrambleText($("modal-recovery-key"), recoveryKey, 1300);
    $("btn-confirm-recovery").onclick = () => {
      $("modal-recovery").classList.add("hidden");
      state.pendingRecoveryKey = null;
      if (onDone) onDone();
    };
  }

