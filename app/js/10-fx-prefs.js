  // --- Offline Local FX & Vault Preferences Helpers (Zero Network, Zero Raw-Evidence Mutation) ---
  function loadFxPreferences() {
    state.fxTargetPref = "CNY";
    state.fxRatesToCny = { ...DEFAULT_FX_RATES_TO_CNY };
    try {
      const savedTarget = localStorage.getItem(FX_TARGET_STORE_KEY);
      if (savedTarget && FX_CURRENCIES.includes(savedTarget)) {
        state.fxTargetPref = savedTarget;
      }
    } catch (_) {}
    try {
      const raw = localStorage.getItem(FX_RATES_STORE_KEY);
      if (raw) {
        const parsed = JSON.parse(raw);
        const map = parsed && typeof parsed === "object" ? (parsed.rates || parsed) : null;
        if (map && typeof map === "object") {
          for (const cur of FX_CURRENCIES) {
            if (cur === "CNY") continue;
            const n = Number(map[cur]);
            if (Number.isFinite(n) && n > 0) state.fxRatesToCny[cur] = n;
          }
          state.fxRatesToCny.CNY = 1;
        }
      }
    } catch (_) {}
  }

  function syncPreferencesFromWorkspace(ws) {
    const prefs = ws?.preferences;
    if (!prefs || typeof prefs !== "object") return;
    state.preferences = prefs;
    const base = String(prefs.base_currency || "CNY").trim().toUpperCase();
    if (FX_CURRENCIES.includes(base)) {
      state.fxTargetPref = base;
      try { localStorage.setItem(FX_TARGET_STORE_KEY, base); } catch (_) {}
    }
    if (prefs.fx_rates && typeof prefs.fx_rates === "object") {
      const merged = { ...DEFAULT_FX_RATES_TO_CNY };
      for (const cur of FX_CURRENCIES) {
        if (cur === "CNY") { merged.CNY = 1; continue; }
        const n = Number(prefs.fx_rates[cur]);
        if (Number.isFinite(n) && n > 0) merged[cur] = n;
      }
      state.fxRatesToCny = merged;
    }
    if (state.insightsScope === null) {
      const defScope = String(prefs.insights_default_scope || "subscription");
      state.insightsScope = ["subscription", "all", "one_time", "reimbursable"].includes(defScope) ? defScope : "subscription";
    }
  }

  function saveFxTargetPref(val) {
    const next = FX_CURRENCIES.includes(val) ? val : "CNY";
    state.fxTargetPref = next;
    try { localStorage.setItem(FX_TARGET_STORE_KEY, next); } catch (_) {}
  }

  function saveFxRates(ratesToCny) {
    const clean = { ...DEFAULT_FX_RATES_TO_CNY };
    for (const cur of FX_CURRENCIES) {
      if (cur === "CNY") { clean.CNY = 1; continue; }
      const n = Number(ratesToCny[cur]);
      if (Number.isFinite(n) && n > 0) clean[cur] = n;
    }
    state.fxRatesToCny = clean;
    try {
      localStorage.setItem(FX_RATES_STORE_KEY, JSON.stringify({ rates: clean, updatedAt: Date.now() }));
    } catch (_) {}
  }

  function resetFxRatesToDefault() {
    state.fxRatesToCny = { ...DEFAULT_FX_RATES_TO_CNY };
    try { localStorage.removeItem(FX_RATES_STORE_KEY); } catch (_) {}
  }

  async function persistVaultPreferences(patch, opts = {}) {
    const body = { ...patch, today: localTodayStr() };
    try {
      const snap = await api("POST", "/api/preferences", body);
      if (snap && snap.vault) {
        state.workspace = snap;
        syncPreferencesFromWorkspace(snap);
        if (!opts.silent) renderWorkspace();
      }
      return true;
    } catch (err) {
      if (err.status === 404) {
        // Older backend without /api/preferences: fall back to localStorage cleanly
        if (patch.base_currency) saveFxTargetPref(patch.base_currency);
        if (patch.fx_rates) saveFxRates(patch.fx_rates);
        if (patch.reset_fx_rates) resetFxRatesToDefault();
        if (!opts.silent && state.workspace) renderWorkspace();
        return false;
      }
      if (!opts.silent) showToast(err.message || "保存偏好设置失败", "error");
      throw err;
    }
  }

  function isFxCustomized() {
    if (state.preferences && typeof state.preferences.user_edited === "boolean") {
      if (state.preferences.user_edited) return true;
    }
    return FX_CURRENCIES.some((cur) => {
      const def = DEFAULT_FX_RATES_TO_CNY[cur];
      const now = state.fxRatesToCny[cur];
      if (!Number.isFinite(now) || !def) return false;
      return Math.abs(now - def) / def > 1e-5;
    });
  }

  function fxReferenceDateLabel() {
    return state.preferences?.fx_reference_date || "2026-11";
  }

  function fxDisclosureCopy() {
    return isFxCustomized()
      ? `按自定义本地汇率折算 · 不联网 · 原件币种不变`
      : `按本地参考汇率（${fxReferenceDateLabel()}）折算 · 不联网 · 原件币种不变`;
  }

  function vaultDistinctCurrencies(ws) {
    const seen = new Set();
    const out = [];
    const add = (c) => {
      const code = String(c || "").trim().toUpperCase();
      if (code && !seen.has(code)) { seen.add(code); out.push(code); }
    };
    (ws?.summary_by_currency || []).forEach((s) => add(s.currency));
    (ws?.items || []).forEach((it) => add(it.amount_fact?.value?.currency));
    (ws?.subscriptions || []).forEach((s) => {
      add(s.upcoming_currency);
      (s.phases || []).forEach((p) => add(p.currency));
    });
    return out;
  }

  function effectiveBaseCurrency(ws) {
    const fromPref = String(ws?.preferences?.base_currency || state.preferences?.base_currency || "").trim().toUpperCase();
    if (FX_CURRENCIES.includes(fromPref)) return fromPref;
    if (state.fxTargetPref && FX_CURRENCIES.includes(state.fxTargetPref)) return state.fxTargetPref;
    return "CNY";
  }

  function effectiveFxTarget(ws) {
    return effectiveBaseCurrency(ws);
  }

  function hasForeignCurrency(ws) {
    const base = effectiveBaseCurrency(ws);
    return vaultDistinctCurrencies(ws).some((c) => c !== base);
  }

  function shouldShowNormalizedSummary(ws, targetCur) {
    const base = targetCur || effectiveBaseCurrency(ws);
    return vaultDistinctCurrencies(ws).some((c) => c !== base);
  }

  function convertCents(cents, fromCur, toCur) {
    if (!toCur || !fromCur) return null;
    const from = String(fromCur).trim().toUpperCase();
    const to = String(toCur).trim().toUpperCase();
    if (!Number.isFinite(cents)) return null;
    if (from === to) return Math.round(cents);
    const rFrom = state.fxRatesToCny[from];
    const rTo = state.fxRatesToCny[to];
    if (!(rFrom > 0 && rTo > 0)) return null;
    return Math.round(cents * (rFrom / rTo));
  }

  function sumNormalizedEntries(entries, targetCur) {
    let totalCents = 0;
    let convertedCount = 0;
    let foreignConverted = false;
    const skippedCurs = new Set();
    const to = String(targetCur || "CNY").trim().toUpperCase();
    for (const [cur, cents] of entries) {
      if (!cents) continue;
      const from = String(cur || "").trim().toUpperCase();
      const nc = convertCents(cents, from, to);
      if (nc === null) {
        if (from) skippedCurs.add(from);
      } else {
        totalCents += nc;
        convertedCount += 1;
        if (from !== to) foreignConverted = true;
      }
    }
    return { totalCents, convertedCount, foreignConverted, skippedCurs: [...skippedCurs] };
  }

  function formatNormalizedEquiv(currency, amountText, targetCur) {
    if (!targetCur || !currency || !amountText) return "";
    if (String(currency).trim().toUpperCase() === targetCur) return "";
    const cents = amountToCents(amountText);
    if (!cents) return "";
    const nc = convertCents(cents, currency, targetCur);
    if (nc === null) return "";
    return `≈ ${formatMoneyShort(targetCur, centsToText(nc))}`;
  }

  function renderFxTargetOptionsHtml(activeVal, includeOffLabel) {
    const opts = [];
    if (includeOffLabel) {
      opts.push(`<option value="OFF" ${activeVal === "OFF" || !activeVal ? "selected" : ""}>${esc(includeOffLabel)}</option>`);
    }
    for (const cur of FX_CURRENCIES) {
      opts.push(`<option value="${cur}" ${activeVal === cur ? "selected" : ""}>${cur} · ${esc(CURRENCY_NAMES[cur] || cur)}</option>`);
    }
    return opts.join("");
  }

  function formatRateForInput(val) {
    if (!Number.isFinite(val) || val <= 0) return "";
    const prec = val >= 100 ? 2 : val >= 1 ? 4 : val >= 0.01 ? 5 : 6;
    return Number(val.toFixed(prec)).toString();
  }

  function withTodayParam(path) {
    const sep = path.includes("?") ? "&" : "?";
    return `${path}${sep}today=${encodeURIComponent(localTodayStr())}`;
  }

  // --- Offline FX Settings Modal ---
  function renderFxModalGrid(baseCur) {
    const grid = $("fx-rates-grid");
    const usedCurs = new Set(vaultDistinctCurrencies(state.workspace));
    const refBase = FX_CURRENCIES.includes(baseCur) ? baseCur : "CNY";
    const baseRateToCny = state.fxRatesToCny[refBase] || DEFAULT_FX_RATES_TO_CNY[refBase] || 1;
    const others = FX_CURRENCIES.filter((c) => c !== refBase);
    others.sort((a, b) => {
      const au = usedCurs.has(a) ? 0 : 1;
      const bu = usedCurs.has(b) ? 0 : 1;
      if (au !== bu) return au - bu;
      return FX_CURRENCIES.indexOf(a) - FX_CURRENCIES.indexOf(b);
    });
    const subEl = $("fx-modal-sub");
    if (subEl) {
      subEl.textContent = `离线参考汇率（${fxReferenceDateLabel()}）随账本保存 · 不联网 · 原件币种永不改动`;
    }
    $("fx-base-caption").textContent = `1 单位外币约合多少 ${refBase}（${CURRENCY_NAMES[refBase] || refBase}）`;
    const badge = $("fx-custom-badge");
    const custom = isFxCustomized();
    badge.textContent = custom ? "已自定义本地汇率" : `参考汇率 · ${fxReferenceDateLabel()}`;
    badge.className = `micro-pill ${custom ? "blue" : "slate"}`;

    grid.innerHTML = others.map((cur) => {
      const rToCny = state.fxRatesToCny[cur] || DEFAULT_FX_RATES_TO_CNY[cur] || 1;
      const rel = rToCny / baseRateToCny;
      const inUse = usedCurs.has(cur);
      return `
        <label class="fx-rate-row ${inUse ? "in-use" : ""}">
          <div class="fx-rate-meta">
            <span class="fx-rate-code">1 ${esc(cur)} ${inUse ? `<span class="micro-pill blue">账本在用</span>` : ""}</span>
            <span class="fx-rate-name">${esc(CURRENCY_NAMES[cur] || cur)}</span>
          </div>
          <div class="fx-rate-input-wrap">
            <input type="text" inputmode="decimal" class="fx-rate-input" data-fx-rate-cur="${esc(cur)}" value="${esc(formatRateForInput(rel))}" autocomplete="off" spellcheck="false" aria-label="1 ${esc(cur)} 约合 ${esc(refBase)} 汇率">
            <span class="fx-rate-unit">${esc(refBase)}</span>
          </div>
        </label>
      `;
    }).join("");
  }

  function openFxModal() {
    const modal = $("modal-fx");
    if (!modal) return;
    state.fxReturnFocus = document.activeElement;
    const activeTarget = effectiveBaseCurrency(state.workspace);
    const sel = $("fx-target-select");
    sel.innerHTML = renderFxTargetOptionsHtml(activeTarget, null);
    sel.value = activeTarget;
    $("fx-error").classList.add("hidden");
    renderFxModalGrid(activeTarget);
    modal.classList.remove("hidden");
    requestAnimationFrame(() => sel.focus());
  }

  function closeFxModal() {
    const modal = $("modal-fx");
    if (!modal || modal.classList.contains("hidden")) return;
    modal.classList.add("hidden");
    const ret = state.fxReturnFocus;
    state.fxReturnFocus = null;
    if (ret && ret.isConnected) try { ret.focus(); } catch (_) {}
  }

  function bindFxQuickControls(root) {
    if (!root) return;
    root.querySelectorAll("[data-fx-quick-select]").forEach((sel) => {
      sel.addEventListener("change", async () => {
        const nextCur = sel.value;
        saveFxTargetPref(nextCur);
        try {
          await persistVaultPreferences({ base_currency: nextCur });
          showToast(`已切换主统计币种为 ${nextCur}（本地参考汇率）`, "ok");
        } catch (_) {}
      });
    });
    root.querySelectorAll("[data-open-fx]").forEach((btn) => {
      btn.addEventListener("click", openFxModal);
    });
  }

