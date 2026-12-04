  // --- Bootstrap & Lobby ---
  async function boot() {
    try {
      applyTheme(localStorage.getItem("subvault_ui_theme_v3") || "gallery");
    } catch (_) {
      applyTheme("gallery");
    }
    loadFxPreferences();
    bindEvents();
    if (!SESSION_TOKEN) {
      showToast("本地会话凭证已失效，请重新打开 SubVault 终端输出的链接或重启 subvault-app。", "error");
      showLobbyScreen();
      return;
    }
    try {
      const info = await api("GET", "/api/bootstrap");
      state.bootstrap = info;
      if (info.features && info.features.reextract === false) state.reextractSupported = false;
      if (info.features && info.features.mail_sync === false) state.mailSyncSupported = false;
      $("dock-nav-mail")?.classList.toggle("hidden", state.mailSyncSupported === false);
      const curs = info.currencies || FX_CURRENCIES;
      populateCurrencySelect($("ed-currency"), curs);
      populateCurrencySelect($("man-currency"), curs);
      $("create-path").value = info.default_vault_path || "";

      const recents = info.recent_vaults || [];
      renderRecentVaults(recents);
      if (recents.length > 0) {
        selectRecentVault(recents[0]);
        setLobbyTab("unlock");
      } else {
        $("unlock-path").value = info.default_vault_path || "";
        setLobbyTab("create");
      }

      if (info.active_vault) {
        await refreshWorkspace();
        showWorkspaceScreen();
      } else {
        showLobbyScreen();
      }
    } catch (err) {
      showToast(err.message, "error");
    }
  }

  function populateCurrencySelect(sel, list) {
    if (!sel) return;
    sel.innerHTML = list.map((c) => `<option value="${esc(c)}">${esc(c)} ${esc(CURRENCY_SYMBOLS[c] || "")}</option>`).join("");
  }

  function setLobbyTab(tab) {
    state.lobbyTab = tab;
    document.querySelectorAll("[data-lobby-tab]").forEach((b) => {
      b.classList.toggle("active", b.getAttribute("data-lobby-tab") === tab);
    });
    $("lobby-pane-unlock").classList.toggle("hidden", tab !== "unlock");
    $("lobby-pane-create").classList.toggle("hidden", tab !== "create");
  }

  function renderRecentVaults(recent) {
    const box = $("recent-vaults-list");
    const empty = $("recent-vaults-empty");
    if (!recent.length) { box.innerHTML = ""; empty.classList.remove("hidden"); return; }
    empty.classList.add("hidden");
    box.innerHTML = recent.map((v, idx) => `
      <button type="button" class="recent-item" data-recent-idx="${idx}">
        <div style="min-width:0">
          <div class="recent-item-name">${esc(v.name)}</div>
          <div class="recent-item-path">${esc(v.path)}</div>
        </div>
        <span class="micro-pill ${v.needs_passphrase ? "green" : "slate"}">${v.needs_passphrase ? "已加密" : "系统盘"}</span>
      </button>
    `).join("");
    box.querySelectorAll("[data-recent-idx]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const target = recent[Number(btn.getAttribute("data-recent-idx"))];
        if (target) { setLobbyTab("unlock"); selectRecentVault(target); }
      });
    });
  }

  function selectRecentVault(v) {
    $("unlock-path").value = v.path || "";
    setUnlockMode(v.needs_passphrase ? "passphrase" : "os-disk");
    if (v.needs_passphrase) $("unlock-passphrase").focus();
  }

  function setUnlockMode(mode) {
    state.unlockMode = mode;
    document.querySelectorAll("[data-unlock-mode]").forEach((b) => {
      b.classList.toggle("active", b.getAttribute("data-unlock-mode") === mode);
    });
    $("unlock-passphrase-wrap").classList.toggle("hidden", mode !== "passphrase");
    $("unlock-recovery-wrap").classList.toggle("hidden", mode !== "recovery");
  }

  function resetVaultUiState() {
    state.workspace = null;
    state.preferences = null;
    state.subscriptionsById = new Map();
    state.subscriptionBySourceId = new Map();
    state.groups = [];
    state.activeNav = "assets";
    state.collection = "all";
    state.accountFilter = "";
    state.currencyFilter = "";
    state.categoryFilter = "";
    state.searchQuery = "";
    state.insightsScope = null;
    state.insightsExcludeReimbursed = false;
    state.insightsCurrency = "ALL";
    state.heroFxOpen = false;
    state.simCutIds.clear();
    state.triageSkippedIds.clear();
    state.triageBatchMode = false;
    state.triageSelectedIds.clear();
    state.triageBatchConfirm = false;
    state.triageLastCheckedIdx = -1;
    state.secondaryBatchMode = false;
    state.secondarySelectedIds.clear();
    state.secondaryBatchConfirm = false;
    state.secondaryLastCheckedIdx = -1;
    state.csvUiState.clear();
    state.selectedSourceId = null;
    state.drawerCancelOpen = false;
    state.editPhases = [];
    state.editClearPeriod = false;
    state.textViewActive = false;
    state.lastRedactedText = "";
    state.simScope = "auto";
    state.importSummary = null;
    if (state.mail && state.mail.tempSecrets) state.mail.tempSecrets.clear();
    state.mail = createInitialMailState();
    countMemory.clear();
    revokeBlobUrls();
    if ($("import-summary-banner")) { $("import-summary-banner").classList.add("hidden"); $("import-summary-banner").innerHTML = ""; }
    if ($("search-box")) $("search-box").value = "";
    if ($("filter-account")) $("filter-account").value = "";
    if ($("chk-zip-ack")) $("chk-zip-ack").checked = false;
    if ($("chk-dir-ack")) $("chk-dir-ack").checked = false;
    if ($("export-dir-result")) $("export-dir-result").classList.add("hidden");
    if ($("verify-dir-result")) $("verify-dir-result").classList.add("hidden");
    if ($("rotate-current-pass")) $("rotate-current-pass").value = "";
    if ($("rotate-new-pass")) $("rotate-new-pass").value = "";
    if ($("rotate-new-pass-confirm")) $("rotate-new-pass-confirm").value = "";
    if ($("chk-rotate-recovery")) $("chk-rotate-recovery").checked = false;
    closeFxModal();
    closeImageLightbox();
    closeDrawer();
  }

  function showLobbyScreen() {
    sceneKey = "";
    $("screen-lobby").classList.remove("hidden");
    $("screen-workspace").classList.add("hidden");
    closeDrawer();
    window.scrollTo(0, 0);
  }

  function showWorkspaceScreen() {
    sceneKey = "";
    $("screen-lobby").classList.add("hidden");
    $("screen-workspace").classList.remove("hidden");
    renderWorkspace();
    window.scrollTo(0, 0);
    requestAnimationFrame(() => moveDockGlider(true));
  }

  async function refreshWorkspace() {
    const snap = await api("GET", withTodayParam("/api/workspace"));
    state.workspace = snap;
    renderWorkspace();
    if (state.selectedSourceId) {
      const stillThere = (snap.items || []).find((i) => i.source_id === state.selectedSourceId);
      if (stillThere) renderDrawer(stillThere);
      else closeDrawer();
    }
  }

  function navigateTo(navKey, collectionKey) {
    const navChanged = state.activeNav !== navKey;
    state.activeNav = navKey;
    if (navKey === "assets" && collectionKey !== undefined) state.collection = collectionKey;

    document.querySelectorAll("[data-nav]").forEach((b) => {
      b.classList.toggle("active", b.getAttribute("data-nav") === navKey);
    });
    moveDockGlider();
    ["assets", "calendar", "insights", "mail", "triage", "security"].forEach((name) => {
      $(`pane-${name}`)?.classList.toggle("hidden", name !== navKey);
    });
    if (navChanged) {
      window.scrollTo(0, 0);
      if (motionOK()) pulseClass($(`pane-${navKey}`), "pane-enter", 420);
    }
    if (navKey === "security") markScene("security");
    if (navKey === "mail") markScene("mail");

    if (state.workspace) {
      if (navKey === "assets") renderAssetsPane(state.workspace);
      else if (navKey === "calendar") renderCalendarPane(state.workspace);
      else if (navKey === "insights") renderInsightsPane(state.workspace);
      else if (navKey === "mail") openMailPane();
      else if (navKey === "triage") renderTriagePane(state.workspace);
      else if (navKey === "security") renderSecurityAttention(state.workspace);
    }
  }

  function getSecurityAttentionBuckets(ws) {
    const items = ws.items || [];
    const needs = items.filter((i) => i.status_flags.needs_manual_entry || getConflictFlags(i).hasAnyConflict || isActiveCreditWarning(i));
    const dups = items.filter((i) => i.status_flags.has_duplicate);
    return { needs, dups };
  }

  function syncTriageBadge(ws) {
    const triageCount = getTriageQueue(ws).length;
    const triEl = $("cnt-triage");
    triEl.textContent = String(triageCount);
    triEl.classList.toggle("hidden", triageCount === 0);
    moveDockGlider();
  }

  function getCorruptedCount(ws) {
    if (typeof ws?.vault?.corrupted_count === "number") return ws.vault.corrupted_count;
    return (ws?.items || []).filter((i) => i.object_intact === false).length;
  }

  // --- Workspace Rendering ---
  function renderWorkspace() {
    const ws = state.workspace;
    if (!ws) return;
    syncPreferencesFromWorkspace(ws);
    const v = ws.vault;
    const ac = ws.asset_counts || {};
    state.subscriptionsById = new Map();
    state.subscriptionBySourceId = new Map();
    for (const sub of ws.subscriptions || []) {
      if (!sub?.subscription_id) continue;
      state.subscriptionsById.set(sub.subscription_id, sub);
      for (const sid of sub.linked_source_ids || []) {
        state.subscriptionBySourceId.set(sid, sub);
      }
      if (sub.latest_source_id) state.subscriptionBySourceId.set(sub.latest_source_id, sub);
    }
    for (const it of ws.items || []) {
      if (it.subscription_id && state.subscriptionsById.has(it.subscription_id)) {
        state.subscriptionBySourceId.set(it.source_id, state.subscriptionsById.get(it.subscription_id));
      }
    }

    state.groups = buildAssetGroups(ws);
    const subGroupCount = state.groups.filter((g) => g.kind === "subscription").length;
    const corruptedCount = getCorruptedCount(ws);

    $("mh-vault-name").textContent = v.name || "我的账本";
    $("mh-vault-dot").className = `vp-dot ${v.encrypted ? "green" : "slate"}`;
    $("vp-vault-status").textContent = v.encrypted ? "本地加密 · 离线运行" : "系统盘免密 · 离线运行";
    $("vp-vault-path").textContent = v.path || "";

    $("zip-ack-row").classList.toggle("hidden", !v.encrypted);
    $("dir-ack-row").classList.toggle("hidden", !v.encrypted);
    $("card-security-rotate").classList.toggle("hidden", !v.encrypted);

    $("cnt-all").textContent = String((ws.items || []).length);
    $("cnt-sub").textContent = subGroupCount > 0 ? String(subGroupCount) : "";
    $("cnt-lic").textContent = ac.license > 0 ? String(ac.license) : "";
    $("cnt-hw").textContent = ac.hardware > 0 ? String(ac.hardware) : "";
    $("cnt-reimb").textContent = ac.reimbursable > 0 ? String(ac.reimbursable) : "";
    $("cnt-csv").textContent = v.csv_statement_count > 0 ? String(v.csv_statement_count) : "";

    syncTriageBadge(ws);

    // 备份角标仅展示真实原件完整性异常数（不再重复展示待整理或已跳过的防重数）
    const attnEl = $("cnt-attention");
    attnEl.textContent = String(corruptedCount);
    attnEl.classList.toggle("hidden", corruptedCount === 0);
    attnEl.classList.toggle("rose", corruptedCount > 0);

    $("dock-nav-mail")?.classList.toggle("hidden", state.mailSyncSupported === false);
    syncAiConfigUi(ws.ai_config);
    syncAccountDropdown(ws);
    renderAssetsPane(ws);
    if (state.activeNav === "calendar") renderCalendarPane(ws);
    if (state.activeNav === "insights") renderInsightsPane(ws);
    if (state.activeNav === "mail" && state.mail && !state.mail.loaded) openMailPane();
    if (state.activeNav === "triage") renderTriagePane(ws);
    if (state.activeNav === "security") renderSecurityAttention(ws);
    moveDockGlider();
  }

  function syncAccountDropdown(ws) {
    const sel = $("filter-account");
    const accounts = ws.accounts || [];
    sel.innerHTML = `<option value="">所有账号</option>` +
      accounts.map((a) => `<option value="${esc(a)}">${esc(a)}</option>`).join("");
    const namedFilter = state.accountFilter && state.accountFilter !== UNGROUPED_ACCOUNT ? state.accountFilter : "";
    sel.value = namedFilter;
    // 只有一个（或没有）账号且未激活命名筛选时，筛选无意义，直接隐藏
    sel.classList.toggle("hidden", accounts.length <= 1 && !namedFilter);
  }

