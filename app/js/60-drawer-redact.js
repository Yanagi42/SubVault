  function trapFocusIn(container, e) {
    if (e.key !== "Tab" || !container || container.classList.contains("hidden")) return;
    const focusable = [...container.querySelectorAll('button:not([disabled]), [href], input:not([disabled]):not([type="hidden"]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])')]
      .filter((el) => el.offsetParent !== null);
    if (!focusable.length) return;
    const first = focusable[0];
    const last = focusable[focusable.length - 1];
    if (e.shiftKey && document.activeElement === first) {
      e.preventDefault();
      last.focus();
    } else if (!e.shiftKey && document.activeElement === last) {
      e.preventDefault();
      first.focus();
    }
  }

  // --- Floating Detail Drawer ---
  function openDrawer(item, defaultTab) {
    if (!state.selectedSourceId) state.drawerReturnFocus = document.activeElement;
    state.selectedSourceId = item.source_id;
    state.drawerCancelOpen = false;
    state.textViewActive = false;
    state.lastRedactedText = "";
    state.lastRedactedHtml = null;
    state.lastRedactedSourceId = null;
    state.lastRedactedLines = [];
    state.lastRedactedCounts = null;
    state.redactViewMode = "visual";
    state.redactUntouchedOnly = false;
    hideRedactSelectionPopover();
    $("redact-result-wrap").classList.add("hidden");
    $("redact-custom-terms").value = "";
    renderRedactTermChips();
    if ($("chk-redact-untouched")) $("chk-redact-untouched").checked = false;
    if ($("redact-visual-wrap")) $("redact-visual-wrap").innerHTML = "";
    if ($("redact-text-wrap")) $("redact-text-wrap").innerHTML = "";
    if ($("redact-raw-wrap")) {
      $("redact-raw-wrap").innerHTML = "";
      delete $("redact-raw-wrap").dataset.rawLoadedSid;
    }
    $("delete-confirm-bar").classList.add("hidden");
    $("btn-ask-delete-item").classList.remove("hidden");
    $("drawer-backdrop").classList.remove("hidden", "closing");
    $("detail-drawer").classList.remove("hidden", "closing");

    const isCsv = item.status_flags && item.status_flags.is_csv_statement;
    $("dtab-csv-btn").classList.toggle("hidden", !isCsv);
    $("csv-rows-container").dataset.csvLimit = "100";
    const initialTab = defaultTab || (isCsv ? "csv" : item.status_flags?.needs_manual_entry ? "edit" : "summary");
    state.activeDrawerTab = initialTab;
    renderDrawer(item);
    switchDrawerTab(initialTab);
    requestAnimationFrame(() => $("btn-close-drawer")?.focus());
  }

  function closeDrawer() {
    hideRedactSelectionPopover();
    const returnTo = state.drawerReturnFocus;
    state.drawerReturnFocus = null;
    state.selectedSourceId = null;
    revokeBlobUrls();
    const drawer = $("detail-drawer");
    const back = $("drawer-backdrop");
    if (drawer.classList.contains("hidden") || !motionOK()) {
      drawer.classList.add("hidden");
      back.classList.add("hidden");
      if (returnTo && returnTo.isConnected) try { returnTo.focus(); } catch (_) {}
      return;
    }
    drawer.classList.add("closing");
    back.classList.add("closing");
    setTimeout(() => {
      drawer.classList.remove("closing");
      back.classList.remove("closing");
      if (state.selectedSourceId) return;
      drawer.classList.add("hidden");
      back.classList.add("hidden");
      if (returnTo && returnTo.isConnected) try { returnTo.focus(); } catch (_) {}
    }, 190);
  }

  function switchDrawerTab(tab) {
    hideRedactSelectionPopover();
    state.activeDrawerTab = tab;
    document.querySelectorAll(".dtab").forEach((b) => b.classList.toggle("active", b.getAttribute("data-dtab") === tab));
    ["summary", "edit", "evidence", "csv", "history", "redact"].forEach((n) => $(`dpane-${n}`).classList.toggle("hidden", n !== tab));
    if (tab === "evidence" && state.selectedSourceId) {
      loadEvidencePreview(state.selectedSourceId);
    } else if (tab === "redact" && state.selectedSourceId) {
      if (state.lastRedactedSourceId !== state.selectedSourceId) {
        runSourceRedaction();
      }
    } else if (tab === "summary" && state.selectedSourceId) {
      const box = $("dpane-summary");
      if (box.dataset.previewLoadedSid !== state.selectedSourceId) {
        const item = (state.workspace?.items || []).find((i) => i.source_id === state.selectedSourceId);
        if (item) {
          box.dataset.previewLoadedSid = item.source_id;
          loadAuthedPreviewInto(box.querySelector("[data-ds-preview]"), item);
        }
      }
    }
  }

  function classifyRedactToken(tok) {
    if (tok.startsWith("[REDACTED_TERM_")) return "rpill-term";
    if (tok.startsWith("[REDACTED_FIELD_")) return "rpill-field";
    if (tok.startsWith("[REDACTED_EMAIL_")) return "rpill-email";
    if (tok.startsWith("[REDACTED_ID_")) return "rpill-id";
    if (tok.startsWith("[AMOUNT_")) return "rpill-amount";
    if (tok.startsWith("[DATE_")) return "rpill-date";
    return "rpill-url";
  }

  function highlightRedactLineHtml(line) {
    const re = /\[(?:REDACTED_[A-Z]+_\d+|AMOUNT_\d+|DATE_[A-Z_]+_\d+|STRIPPED_[A-Z]+)\]/g;
    let out = "";
    let last = 0;
    let m;
    while ((m = re.exec(line)) !== null) {
      if (m.index > last) out += esc(line.slice(last, m.index));
      const tok = m[0];
      out += `<mark class="rpill ${classifyRedactToken(tok)}">${esc(tok)}</mark>`;
      last = m.index + tok.length;
    }
    if (last < line.length) out += esc(line.slice(last));
    return out || "&nbsp;";
  }

  function renderRedactBreakdown(counts) {
    const box = $("redact-breakdown");
    if (!box) return;
    if (!counts || typeof counts !== "object") { box.innerHTML = ""; return; }
    const specs = [
      ["custom_terms", "自定义词", "rc-term"],
      ["header_fields", "敏感字段", "rc-field"],
      ["emails", "邮箱", "rc-email"],
      ["identifiers", "编号/卡号/电话", "rc-id"],
      ["amounts", "金额", "rc-amount"],
      ["dates", "日期", "rc-date"],
      ["urls_and_ips", "网址/IP", ""],
    ];
    const chips = specs
      .filter(([k]) => Number(counts[k]) > 0)
      .map(([k, label, cls]) => `<span class="redact-chip ${cls}">${esc(label)} ${Number(counts[k])}</span>`);
    const stripped = Number(counts.stripped_scripts || 0) + Number(counts.stripped_styles || 0) + Number(counts.stripped_comments || 0);
    if (stripped > 0) chips.push(`<span class="redact-chip">移除脚本/样式 ${stripped}</span>`);
    box.innerHTML = chips.join("");
  }

  function renderRedactHighlightedText() {
    const wrap = $("redact-text-wrap");
    if (!wrap) return;
    const lines = (state.lastRedactedText || "").split("\n");
    const redactedSet = new Set(Array.isArray(state.lastRedactedLines) ? state.lastRedactedLines : []);
    const untouchedOnly = Boolean(state.redactUntouchedOnly);
    const tokenRe = /\[(?:REDACTED_[A-Z]+_\d+|AMOUNT_\d+|DATE_[A-Z_]+_\d+|STRIPPED_[A-Z]+)\]/;
    const rows = [];
    let shown = 0;
    for (let idx = 0; idx < lines.length; idx++) {
      const ln = idx + 1;
      const text = lines[idx];
      const isMeta = text.startsWith("=== ") || text.startsWith("# ") || text.startsWith("<!--") || text === "-->" || text.startsWith("--- ");
      const hasRedaction = redactedSet.has(ln) || tokenRe.test(text);
      if (untouchedOnly && (hasRedaction || isMeta || !text.trim())) continue;
      shown += 1;
      rows.push(
        `<div class="redact-line ${hasRedaction ? "is-redacted" : ""} ${isMeta ? "is-meta" : ""}">` +
        `<span class="redact-ln">${ln}</span>` +
        `<span class="redact-lt">${highlightRedactLineHtml(text)}</span>` +
        `</div>`
      );
    }
    if (!rows.length) {
      wrap.innerHTML = `<div class="redact-empty-filter">${untouchedOnly ? "所有正文中均已命中脱敏替换，没有未替换行。" : "（无脱敏文本输出）"}</div>`;
    } else {
      wrap.innerHTML = rows.join("");
    }
    wrap.dataset.shownCount = String(shown);
  }

  function parseCustomRedactTerms() {
    const raw = $("redact-custom-terms")?.value || "";
    const out = [];
    const seen = new Set();
    for (const part of raw.split(/[,，\n]/)) {
      const t = part.trim();
      if (!t) continue;
      const key = t.toLowerCase();
      if (seen.has(key)) continue;
      seen.add(key);
      out.push(t);
    }
    return out;
  }

  function renderRedactTermChips() {
    const box = $("redact-term-chips");
    if (!box) return;
    const terms = parseCustomRedactTerms();
    if (!terms.length) {
      box.classList.add("hidden");
      box.innerHTML = "";
      return;
    }
    box.classList.remove("hidden");
    box.innerHTML =
      `<span class="redact-term-label">已手动隐藏：</span>` +
      terms.map((t, idx) =>
        `<span class="redact-term-pill" title="${esc(t)}"><span>${esc(t)}</span>` +
        `<button type="button" data-remove-redact-term="${idx}" aria-label="移除 ${esc(t)}">×</button></span>`
      ).join("") +
      `<button type="button" class="redact-term-clear" id="btn-redact-clear-terms">清空</button>`;
  }

  function hideRedactSelectionPopover() {
    state.pendingRedactSelection = "";
    const pop = $("redact-sel-popover");
    if (pop) pop.classList.add("hidden");
  }

  function hideRedactSelectionPopoverOnScroll() {
    if (Date.now() - (state.redactPopShownAt || 0) < 150) return;
    hideRedactSelectionPopover();
  }

  function sanitizeSwipeRedactCandidate(raw) {
    const s = String(raw || "").replace(/[\u00a0\t]+/g, " ").trim();
    if (!s || s.length > 120 || /\r|\n/.test(s)) return "";
    // Reject selections consisting purely of existing redaction placeholders
    const stripped = s
      .replace(/\[(?:REDACTED_[A-Z]+_\d+|AMOUNT_\d+|DATE_[A-Z_]+_\d+|STRIPPED_[A-Z]+|图片已隐藏[^\]]*)\]/g, "")
      .trim();
    if (!stripped) return "";
    return s;
  }

  function showRedactSelectionPopover(text, clientX, topY, bottomY) {
    const pop = $("redact-sel-popover");
    const btn = $("btn-redact-pop-hide");
    if (!pop || !btn) return;
    state.pendingRedactSelection = text;
    const shortLabel = text.length > 22 ? `${text.slice(0, 22)}…` : text;
    btn.textContent = `隐藏「${shortLabel}」`;
    btn.title = `追加到脱敏词列表并立即刷新：${text}`;
    const vw = window.innerWidth || 1024;
    const vh = window.innerHeight || 768;
    const clampedX = Math.max(140, Math.min(vw - 140, clientX));
    const placeBelow = topY < 56;
    const rawY = placeBelow ? bottomY + 8 : topY - 8;
    const clampedY = placeBelow
      ? Math.max(16, Math.min(vh - 48, rawY))
      : Math.max(48, Math.min(vh - 16, rawY));
    pop.classList.toggle("below", placeBelow);
    pop.style.left = `${Math.round(clampedX)}px`;
    pop.style.top = `${Math.round(clampedY)}px`;
    state.redactPopShownAt = Date.now();
    pop.classList.remove("hidden");
  }

  function inspectRedactSelection(win, containerEl, iframeEl) {
    if (!win || !win.getSelection) return;
    const sel = win.getSelection();
    if (!sel || sel.isCollapsed || sel.rangeCount === 0) {
      hideRedactSelectionPopover();
      return;
    }
    const range = sel.getRangeAt(0);
    if (containerEl && !containerEl.contains(range.commonAncestorContainer)) {
      hideRedactSelectionPopover();
      return;
    }
    const text = sanitizeSwipeRedactCandidate(sel.toString());
    if (!text) {
      hideRedactSelectionPopover();
      return;
    }
    const rect = range.getBoundingClientRect();
    if (!rect || (rect.width === 0 && rect.height === 0)) {
      hideRedactSelectionPopover();
      return;
    }
    const offset = iframeEl ? iframeEl.getBoundingClientRect() : { left: 0, top: 0 };
    const cx = offset.left + rect.left + rect.width / 2;
    const topY = offset.top + rect.top;
    const bottomY = offset.top + rect.bottom;
    showRedactSelectionPopover(text, cx, topY, bottomY);
  }

  function addCustomRedactTerm(term) {
    const cleaned = sanitizeSwipeRedactCandidate(term);
    if (!cleaned) {
      showToast("请先在下方用鼠标划选要隐藏的词（单行，非占位符）", "info");
      return;
    }
    const inp = $("redact-custom-terms");
    const existing = parseCustomRedactTerms();
    if (!existing.some((t) => t.toLowerCase() === cleaned.toLowerCase())) {
      existing.push(cleaned);
      inp.value = existing.join(", ");
    }
    hideRedactSelectionPopover();
    renderRedactTermChips();
    try { window.getSelection?.()?.removeAllRanges(); } catch (_) {}
    runSourceRedaction({ preserveScroll: true, addedTerm: cleaned });
  }

  function getActiveRedactSelectionText() {
    if (state.pendingRedactSelection) return state.pendingRedactSelection;
    if (state.redactViewMode === "visual") {
      const iframe = $("redact-visual-wrap")?.querySelector("iframe");
      try {
        const s = iframe?.contentWindow?.getSelection?.()?.toString() || "";
        if (s.trim()) return s.trim();
      } catch (_) {}
    }
    return (window.getSelection ? window.getSelection().toString() : "").trim();
  }

  function captureRedactScrollPosition() {
    if (state.redactViewMode === "visual") {
      const iframe = $("redact-visual-wrap")?.querySelector("iframe");
      try {
        return iframe?.contentDocument?.documentElement?.scrollTop || iframe?.contentDocument?.body?.scrollTop || 0;
      } catch (_) {
        return 0;
      }
    }
    if (state.redactViewMode === "text") {
      return $("redact-text-wrap")?.scrollTop || 0;
    }
    return 0;
  }

  function renderRedactView(restoreScrollTop = null) {
    hideRedactSelectionPopover();
    const hasVisual = Boolean(state.lastRedactedHtml);
    const visualBtn = $("btn-redact-mode-visual");
    if (visualBtn) visualBtn.classList.toggle("hidden", !hasVisual);
    if (!hasVisual && state.redactViewMode === "visual") {
      state.redactViewMode = "text";
    }
    const mode = state.redactViewMode || (hasVisual ? "visual" : "text");
    document.querySelectorAll("[data-redact-mode]").forEach((b) => {
      b.classList.toggle("active", b.getAttribute("data-redact-mode") === mode);
    });
    const canSwipe = mode === "visual" || mode === "text";
    $("redact-text-tools")?.classList.toggle("hidden", !canSwipe);
    $("lbl-redact-untouched")?.classList.toggle("hidden", mode !== "text");
    $("redact-swipe-tip")?.classList.toggle("hidden", !canSwipe);
    $("redact-visual-wrap")?.classList.toggle("hidden", mode !== "visual");
    $("redact-text-wrap")?.classList.toggle("hidden", mode !== "text");
    $("redact-raw-wrap")?.classList.toggle("hidden", mode !== "raw");

    if (mode === "visual" && hasVisual) {
      const box = $("redact-visual-wrap");
      if (box) {
        const iframe = document.createElement("iframe");
        // Sanitized HTML has zero scripts/URLs and strict CSP `default-src 'none'`;
        // allow-same-origin WITHOUT allow-scripts enables parent-realm swipe-to-redact selection only.
        iframe.setAttribute("sandbox", "allow-same-origin");
        iframe.title = "脱敏可视化排版预览";
        iframe.addEventListener("load", () => {
          try {
            const doc = iframe.contentDocument;
            const win = iframe.contentWindow;
            if (!doc || !win) return;
            if (typeof restoreScrollTop === "number" && restoreScrollTop > 0) {
              doc.documentElement.scrollTop = restoreScrollTop;
              if (doc.body) doc.body.scrollTop = restoreScrollTop;
            }
            const onCheck = () => setTimeout(() => inspectRedactSelection(win, doc.body, iframe), 10);
            doc.addEventListener("mouseup", onCheck);
            doc.addEventListener("keyup", onCheck);
            doc.addEventListener("scroll", hideRedactSelectionPopoverOnScroll, { passive: true });
            doc.addEventListener("mousedown", (ev) => {
              if (ev.button === 0) hideRedactSelectionPopover();
            });
          } catch (_) {}
        });
        iframe.srcdoc = state.lastRedactedHtml;
        box.innerHTML = "";
        box.appendChild(iframe);
      }
    } else if (mode === "text") {
      renderRedactHighlightedText();
      if (typeof restoreScrollTop === "number" && restoreScrollTop > 0) {
        const wrap = $("redact-text-wrap");
        if (wrap) wrap.scrollTop = restoreScrollTop;
      }
    } else if (mode === "raw" && state.selectedSourceId) {
      const rawBox = $("redact-raw-wrap");
      if (rawBox && rawBox.dataset.rawLoadedSid !== state.selectedSourceId) {
        const item = (state.workspace?.items || []).find((i) => i.source_id === state.selectedSourceId);
        if (item) {
          rawBox.dataset.rawLoadedSid = item.source_id;
          loadAuthedPreviewInto(rawBox, item);
        }
      }
    }
  }

  async function runSourceRedaction(opts = {}) {
    const reqSid = state.selectedSourceId;
    if (!reqSid) return;
    const savedScroll = opts.preserveScroll ? captureRedactScrollPosition() : null;
    const terms = parseCustomRedactTerms();
    renderRedactTermChips();
    const btn = $("btn-run-redact");
    const origLabel = btn.textContent;
    btn.disabled = true;
    btn.textContent = "生成中…";
    try {
      const res = await api("POST", "/api/sources/redact", { source_id: reqSid, redact_terms: terms });
      if (state.selectedSourceId !== reqSid) return;
      const firstForSource = state.lastRedactedSourceId !== reqSid;
      state.lastRedactedSourceId = reqSid;
      state.lastRedactedText = res.redacted_text || "";
      state.lastRedactedHtml = typeof res.preview_html === "string" && res.preview_html.trim() ? res.preview_html : null;
      state.lastRedactedLines = Array.isArray(res.redacted_lines) ? res.redacted_lines : [];
      state.lastRedactedCounts = res.counts || null;
      if (firstForSource) {
        state.redactViewMode = state.lastRedactedHtml ? "visual" : "text";
      }
      const total = Number(res.total_redactions || 0);
      $("redact-stats").textContent = `已完成本地脱敏：共替换 ${total} 处敏感信息（不影响原件）。请扫一眼确认无个人姓名、卡号或订单号残留。`;
      renderRedactBreakdown(state.lastRedactedCounts);
      $("redact-result-wrap").classList.remove("hidden");
      renderRedactView(savedScroll);
      if (opts.addedTerm) {
        const shortT = opts.addedTerm.length > 24 ? `${opts.addedTerm.slice(0, 24)}…` : opts.addedTerm;
        showToast(`已追加隐藏「${shortT}」`, "ok");
      }
    } catch (err) {
      if (state.selectedSourceId === reqSid) showToast(err.message, "error");
    } finally {
      btn.disabled = false;
      btn.textContent = state.lastRedactedSourceId === state.selectedSourceId ? "刷新脱敏预览" : origLabel;
    }
  }

  async function reextractSource(sourceId, btnEl) {
    if (!sourceId) return;
    const origText = btnEl ? btnEl.textContent : "";
    if (btnEl) { btnEl.disabled = true; btnEl.textContent = "重新识别中…"; }
    try {
      const res = await api("POST", "/api/sources/reextract", { source_id: sourceId, today: localTodayStr() });
      if (res && Array.isArray(res.items)) {
        state.workspace = res;
        renderWorkspace();
        const ref = res.items.find((i) => i.source_id === state.selectedSourceId);
        if (ref) renderDrawer(ref);
      } else {
        await refreshWorkspace();
      }
      const reInfo = res?.reextract;
      const msg = res?.message
        || (reInfo && reInfo.reextracted_count === 0
          ? "该记录为手动记账或暂无需重新识别的类型，未做改动"
          : "已按最新规则重新识别（已保留人工修改）");
      showToast(msg, "ok");
    } catch (err) {
      if (err.status === 404) {
        state.reextractSupported = false;
        document.querySelectorAll("[data-ds-reextract], #btn-reextract-source").forEach((b) => b.classList.add("hidden"));
        showToast("当前后端版本暂不支持重新识别，升级后可用", "info");
      } else {
        showToast(err.message || "重新识别失败", "error");
      }
    } finally {
      if (btnEl && btnEl.isConnected) { btnEl.disabled = false; btnEl.textContent = origText; }
    }
  }

