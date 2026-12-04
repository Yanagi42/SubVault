  // --- Event Binding ---
  function bindEvents() {
    $("toast-close").addEventListener("click", () => $("toast").classList.add("hidden"));
    $("lobby-theme-btn").addEventListener("click", cycleTheme);
    $("btn-theme-cycle").addEventListener("click", cycleTheme);
    $("btn-privacy-toggle").addEventListener("click", () => togglePrivacy());
    $("btn-cmd-open").addEventListener("click", openCmdPalette);
    $("btn-open-manual").addEventListener("click", openManualModal);
    $("btn-close-manual").addEventListener("click", closeManualModal);
    $("btn-cancel-manual").addEventListener("click", closeManualModal);
    $("btn-import-files").addEventListener("click", (e) => { state.importOrigin = importOriginFor(e.currentTarget); $("file-picker-input").click(); });
    $("btn-import-folder").addEventListener("click", (e) => { state.importOrigin = importOriginFor(e.currentTarget); $("folder-picker-input").click(); });
    bindTiltEffects();
    window.addEventListener("resize", () => moveDockGlider(true));
    $("create-passphrase").addEventListener("input", updateTumblers);
    $("create-passphrase-confirm").addEventListener("input", updateTumblers);

    // Vault pill popover
    const setPopoverOpen = (open) => {
      $("vault-popover").classList.toggle("hidden", !open);
      $("vault-pill-btn").setAttribute("aria-expanded", String(open));
    };
    $("vault-pill-btn").addEventListener("click", (e) => {
      e.stopPropagation();
      setPopoverOpen($("vault-popover").classList.contains("hidden"));
    });
    document.addEventListener("click", (e) => {
      if (!$("vault-popover").contains(e.target) && !$("vault-pill-btn").contains(e.target)) {
        setPopoverOpen(false);
      }
    });

    // Warn before navigating away during an active batch upload or mail sync
    window.addEventListener("beforeunload", (e) => {
      if (state.importBusy || state.mail?.syncing || state.mail?.batchBusy) {
        e.preventDefault();
        e.returnValue = "";
      }
    });

    // FX Settings modal events (vault-persisted via POST /api/preferences)
    $("btn-close-fx")?.addEventListener("click", closeFxModal);
    $("btn-cancel-fx")?.addEventListener("click", closeFxModal);
    $("modal-fx")?.addEventListener("click", (e) => { if (e.target === $("modal-fx")) closeFxModal(); });
    $("fx-target-select")?.addEventListener("change", (e) => {
      renderFxModalGrid(e.target.value || "CNY");
    });
    $("btn-fx-reset")?.addEventListener("click", async () => {
      resetFxRatesToDefault();
      const selVal = $("fx-target-select").value || "CNY";
      try {
        await persistVaultPreferences({ base_currency: selVal, reset_fx_rates: true });
      } catch (_) {}
      renderFxModalGrid(selVal);
      $("fx-error").classList.add("hidden");
      showToast("已恢复内置静态本地参考汇率", "ok");
    });
    $("form-fx-settings")?.addEventListener("submit", async (e) => {
      e.preventDefault();
      const errBox = $("fx-error");
      errBox.classList.add("hidden");
      const baseCur = $("fx-target-select").value || "CNY";
      const inputs = [...document.querySelectorAll("[data-fx-rate-cur]")];
      const parsedRel = {};
      for (const inp of inputs) {
        const cur = inp.getAttribute("data-fx-rate-cur");
        const num = Number(sanitizeAmountInput(inp.value));
        if (!Number.isFinite(num) || num <= 0) {
          errBox.textContent = `${cur} 的汇率必须是大于 0 的数字`;
          errBox.classList.remove("hidden");
          inp.focus();
          return;
        }
        parsedRel[cur] = num;
      }
      const nextRatesToCny = { CNY: 1 };
      if (baseCur === "CNY") {
        for (const [cur, val] of Object.entries(parsedRel)) nextRatesToCny[cur] = val;
      } else {
        const cnyPerBase = 1 / parsedRel.CNY;
        nextRatesToCny[baseCur] = cnyPerBase;
        for (const [cur, val] of Object.entries(parsedRel)) {
          if (cur !== "CNY") nextRatesToCny[cur] = val * cnyPerBase;
        }
      }
      saveFxTargetPref(baseCur);
      saveFxRates(nextRatesToCny);
      try {
        await persistVaultPreferences({ base_currency: baseCur, fx_rates: nextRatesToCny });
        closeFxModal();
        showToast("主币种与本地汇率已保存至账本", "ok");
      } catch (_) {}
    });

    // Receipt image click-to-zoom lightbox events
    const toggleLightboxZoom = () => {
      const stage = $("lightbox-stage");
      const zoomed = stage.classList.toggle("is-zoomed");
      $("btn-lightbox-zoom").textContent = zoomed ? "适合窗口" : "原始尺寸";
    };
    $("btn-lightbox-close")?.addEventListener("click", closeImageLightbox);
    $("btn-lightbox-zoom")?.addEventListener("click", toggleLightboxZoom);
    $("lightbox-img")?.addEventListener("click", (e) => { e.stopPropagation(); toggleLightboxZoom(); });
    $("lightbox-stage")?.addEventListener("click", (e) => { if (e.target === $("lightbox-stage")) closeImageLightbox(); });
    $("btn-lightbox-dl")?.addEventListener("click", () => {
      if (state.lightboxSourceId) {
        downloadAuthedFile(`/api/sources/${encodeURIComponent(state.lightboxSourceId)}/raw?download=1`, state.lightboxFilename);
      }
    });

    // Keyboard shortcuts & dialog focus trap
    document.addEventListener("keydown", (e) => {
      const inInput = ["INPUT", "TEXTAREA", "SELECT"].includes(document.activeElement?.tagName);
      const fxOpen = Boolean($("modal-fx") && !$("modal-fx").classList.contains("hidden"));
      const lbOpen = Boolean($("modal-lightbox") && !$("modal-lightbox").classList.contains("hidden"));
      const anyModalOpen = !$("modal-manual").classList.contains("hidden")
        || !$("modal-recovery").classList.contains("hidden")
        || fxOpen
        || lbOpen
        || state.cmdOpen;
      if (e.key === "Tab") {
        if (lbOpen) { trapFocusIn($("modal-lightbox"), e); return; }
        if (!$("modal-recovery").classList.contains("hidden")) { trapFocusIn($("modal-recovery"), e); return; }
        if (state.cmdOpen) { trapFocusIn($("modal-cmd"), e); return; }
        if (fxOpen) { trapFocusIn($("modal-fx"), e); return; }
        if (!$("modal-manual").classList.contains("hidden")) { trapFocusIn($("modal-manual"), e); return; }
        if (state.selectedSourceId) { trapFocusIn($("detail-drawer"), e); return; }
      }
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
        if (!$("modal-recovery").classList.contains("hidden") || lbOpen) return;
        e.preventDefault();
        if (state.cmdOpen) closeCmdPalette(); else openCmdPalette();
        return;
      }
      if (state.cmdOpen) {
        if (e.key === "Escape") { closeCmdPalette(); return; }
        if (e.key === "ArrowDown") { e.preventDefault(); state.cmdIndex = (state.cmdIndex + 1) % Math.max(1, state.cmdActions.length); renderCmdList($("cmd-input").value); return; }
        if (e.key === "ArrowUp") { e.preventDefault(); state.cmdIndex = (state.cmdIndex - 1 + state.cmdActions.length) % Math.max(1, state.cmdActions.length); renderCmdList($("cmd-input").value); return; }
        if (e.key === "Enter" && state.cmdActions[state.cmdIndex]) { e.preventDefault(); const a = state.cmdActions[state.cmdIndex]; closeCmdPalette(); a.run(); return; }
        return;
      }
      if (e.key === "Escape") {
        setPopoverOpen(false);
        if (lbOpen) { closeImageLightbox(); return; }
        if (fxOpen) { closeFxModal(); return; }
        if (!$("modal-manual").classList.contains("hidden")) { closeManualModal(); return; }
        if (state.selectedSourceId) { closeDrawer(); return; }
      }
      if (!inInput && !anyModalOpen && !state.selectedSourceId && !e.ctrlKey && !e.metaKey && !e.altKey && !$("screen-workspace").classList.contains("hidden")) {
        if (e.key === "/") { e.preventDefault(); navigateTo("assets"); $("search-box").focus(); }
        else if (e.key.toLowerCase() === "p") togglePrivacy();
      }
    });

    $("cmd-input").addEventListener("input", (e) => { state.cmdIndex = 0; renderCmdList(e.target.value); });
    $("modal-cmd").addEventListener("click", (e) => { if (e.target === $("modal-cmd")) closeCmdPalette(); });
    $("modal-manual").addEventListener("click", (e) => { if (e.target === $("modal-manual")) closeManualModal(); });

    // Folder pickers
    document.querySelectorAll("[data-pick-target]").forEach((btn) => btn.addEventListener("click", async () => {
      const targetId = btn.getAttribute("data-pick-target");
      const title = btn.getAttribute("data-pick-title") || "选择文件夹";
      const suffix = btn.getAttribute("data-pick-suffix") || "";
      btn.disabled = true;
      try {
        const res = await api("POST", "/api/pick-folder", { title });
        if (!res.cancelled && res.path) {
          const sep = res.path.includes("\\") ? "\\" : "/";
          $(targetId).value = suffix ? `${res.path.replace(/[\\/]+$/, "")}${sep}${suffix}` : res.path;
        }
      } catch (err) { showToast(err.message, "error"); }
      finally { btn.disabled = false; }
    }));

    // Lobby controls
    document.querySelectorAll("[data-lobby-tab]").forEach((b) => b.addEventListener("click", () => setLobbyTab(b.getAttribute("data-lobby-tab"))));
    document.querySelectorAll("[data-unlock-mode]").forEach((b) => b.addEventListener("click", () => setUnlockMode(b.getAttribute("data-unlock-mode"))));
    document.querySelectorAll('input[name="create-protection"]').forEach((r) => r.addEventListener("change", () => {
      const isPass = r.value === "passphrase";
      $("opt-passphrase").classList.toggle("active", isPass);
      $("opt-os-disk").classList.toggle("active", !isPass);
      $("create-passphrase-fields").classList.toggle("hidden", !isPass);
    }));

    $("form-unlock-vault").addEventListener("submit", async (e) => {
      e.preventDefault();
      const errBox = $("unlock-error"); errBox.classList.add("hidden");
      const btn = $("btn-unlock-submit"); btn.disabled = true; btn.innerHTML = `<span class="dial-spin" aria-hidden="true"></span>正在转动转盘…`;
      try {
        const payload = { path: $("unlock-path").value.trim(), today: localTodayStr() };
        if (state.unlockMode === "passphrase") payload.passphrase = $("unlock-passphrase").value;
        else if (state.unlockMode === "recovery") payload.recovery_key = $("unlock-recovery").value.trim();
        const snap = await api("POST", "/api/vault/unlock", payload);
        $("unlock-passphrase").value = ""; $("unlock-recovery").value = "";
        resetVaultUiState();
        await playVaultDoor(() => { state.workspace = snap; showWorkspaceScreen(); navigateTo("assets", "all"); });
        showToast("金库门已打开，欢迎回来", "ok");
      } catch (err) {
        errBox.textContent = err.message; errBox.classList.remove("hidden");
        if (motionOK()) pulseClass($("form-unlock-vault"), "shake", 520);
      }
      finally { btn.disabled = false; btn.textContent = "打开账本"; }
    });

    $("form-create-vault").addEventListener("submit", async (e) => {
      e.preventDefault();
      const errBox = $("create-error"); errBox.classList.add("hidden");
      const prot = document.querySelector('input[name="create-protection"]:checked').value;
      const pass = $("create-passphrase").value, cpass = $("create-passphrase-confirm").value;
      if (prot === "passphrase") {
        const fail = (msg) => { errBox.textContent = msg; errBox.classList.remove("hidden"); if (motionOK()) pulseClass($("form-create-vault"), "shake", 520); };
        if (pass.length < 6) { fail("密码至少需要 6 位字符"); return; }
        if (pass !== cpass) { fail("两次输入的密码不一致"); return; }
      }
      const btn = $("btn-create-submit"); btn.disabled = true; btn.innerHTML = `<span class="dial-spin" aria-hidden="true"></span>正在浇筑金库…`;
      try {
        const res = await api("POST", "/api/vault/init", { path: $("create-path").value.trim(), protection: prot, passphrase: prot === "passphrase" ? pass : "" });
        $("create-passphrase").value = ""; $("create-passphrase-confirm").value = ""; updateTumblers();
        resetVaultUiState();
        await refreshWorkspace();
        const enter = async () => {
          await playVaultDoor(() => { showWorkspaceScreen(); navigateTo("assets", "all"); });
          launchConfetti({ count: 90 });
          showToast("新金库落成，开始往里放东西吧", "ok");
        };
        if (res.recovery_key) openRecoveryModal(res.recovery_key, enter);
        else await enter();
      } catch (err) {
        errBox.textContent = err.message; errBox.classList.remove("hidden");
        if (motionOK()) pulseClass($("form-create-vault"), "shake", 520);
      }
      finally { btn.disabled = false; btn.textContent = "创建账本"; }
    });

    // Recovery modal
    $("chk-recovery-saved").addEventListener("change", (e) => { $("btn-confirm-recovery").disabled = !e.target.checked; });
    $("btn-copy-recovery").addEventListener("click", async () => {
      if (!state.pendingRecoveryKey) return;
      try { await navigator.clipboard.writeText(state.pendingRecoveryKey); showToast("恢复密钥已复制", "ok"); }
      catch (_) { showToast("请点下载 .txt 备份", "error"); }
    });
    $("btn-download-recovery").addEventListener("click", () => {
      if (state.pendingRecoveryKey) downloadTextFile("SubVault-离线恢复密钥.txt", `# SubVault 离线恢复密钥\n${state.pendingRecoveryKey}\n`);
    });

    // Manual entry modal (1B cadence, promo/trial, auto-collection switch)
    document.querySelectorAll("[data-man-kind]").forEach((b) => b.addEventListener("click", () => setManualAssetKind(b.getAttribute("data-man-kind"))));
    $("btn-man-toggle-key").addEventListener("click", () => {
      const inp = $("man-license-key"), show = inp.type === "password";
      inp.type = show ? "text" : "password"; $("btn-man-toggle-key").textContent = show ? "隐藏" : "显示";
    });
    document.querySelectorAll("[data-man-cycle]").forEach((b) => b.addEventListener("click", () => {
      state.manualCycle = b.getAttribute("data-man-cycle");
      document.querySelectorAll("[data-man-cycle]").forEach((x) => x.classList.toggle("active", x === b));
      $("man-custom-cadence")?.classList.toggle("hidden", state.manualCycle !== "custom");
      updateManualNextDatePreview();
      updateManualPromoPreview();
    }));
    document.querySelectorAll("[data-man-autorenew]").forEach((b) => b.addEventListener("click", () => {
      state.manualAutoRenew = b.getAttribute("data-man-autorenew") === "1";
      document.querySelectorAll("[data-man-autorenew]").forEach((x) => x.classList.toggle("active", x === b));
      updateManualNextDatePreview();
    }));
    $("man-promo-toggle")?.addEventListener("change", (e) => {
      state.manualPromoEnabled = e.target.checked;
      $("man-promo-panel")?.classList.toggle("hidden", !state.manualPromoEnabled);
      if (state.manualPromoEnabled) {
        updateManualPromoPreview();
        $("man-promo-regular")?.focus();
      }
    });
    document.querySelectorAll("[data-man-promo-kind]").forEach((b) => b.addEventListener("click", () => {
      state.manualPromoKind = b.getAttribute("data-man-promo-kind") || "promo";
      document.querySelectorAll("[data-man-promo-kind]").forEach((x) => x.classList.toggle("active", x === b));
      if (state.manualPromoKind === "trial" && !sanitizeAmountInput($("man-amount").value)) {
        $("man-amount").value = "0.00";
      }
      updateManualPromoPreview();
    }));
    document.querySelectorAll("[data-man-promo-dur]").forEach((b) => b.addEventListener("click", () => {
      state.manualPromoDurMode = b.getAttribute("data-man-promo-dur") || "cycles";
      document.querySelectorAll("[data-man-promo-dur]").forEach((x) => x.classList.toggle("active", x === b));
      $("man-promo-cycles-wrap")?.classList.toggle("hidden", state.manualPromoDurMode !== "cycles");
      $("man-promo-end-wrap")?.classList.toggle("hidden", state.manualPromoDurMode !== "date");
      updateManualPromoPreview();
    }));
    ["man-bill-date", "man-amount", "man-currency", "man-cadence-count", "man-cadence-unit", "man-promo-cycles", "man-promo-end-date", "man-promo-regular", "man-share-pct", "man-commit-end", "man-next-bill-date"].forEach((id) => {
      const el = $(id);
      if (!el) return;
      el.addEventListener("input", () => { updateManualNextDatePreview(); updateManualPromoPreview(); });
      el.addEventListener("change", () => { updateManualNextDatePreview(); updateManualPromoPreview(); });
    });
    document.querySelectorAll("[data-man-acc]").forEach((b) => b.addEventListener("click", () => {
      $("man-account").value = b.getAttribute("data-man-acc");
      document.querySelectorAll("[data-man-acc]").forEach((x) => x.classList.toggle("active", x === b));
    }));
    $("form-manual-entry").addEventListener("submit", async (e) => {
      e.preventDefault();
      const cleanedAmt = sanitizeAmountInput($("man-amount").value);
      $("man-amount").value = cleanedAmt;
      if (state.manualKind === "subscription" && state.manualPromoEnabled) {
        const regAmt = sanitizeAmountInput($("man-promo-regular")?.value || "");
        if (!regAmt) {
          showToast("已开启优惠/试用期，请填写恢复后原价", "error");
          $("man-promo-regular")?.focus();
          return;
        }
      }
      const btn = $("btn-submit-manual"); btn.disabled = true;
      try {
        const payload = {
          vendor: $("man-vendor").value, plan_name: $("man-plan").value, currency: $("man-currency").value,
          amount_text: cleanedAmt, billing_cycle: state.manualCycle, account_label: $("man-account").value,
          category: $("man-category").value, bill_date: $("man-bill-date").value, notes: $("man-notes").value, asset_kind: state.manualKind,
          today: localTodayStr(),
        };
        if (state.manualKind === "subscription") {
          const spec = getManualCadenceSpec();
          if (spec) {
            payload.cadence_unit = spec.unit;
            payload.cadence_count = spec.count;
          }
          payload.auto_renew = Boolean(state.manualAutoRenew);
          payload.lifecycle_status = (state.manualPromoEnabled && state.manualPromoKind === "trial") ? "trial" : "active";
          const sharePct = Math.max(1, Math.min(100, Number($("man-share-pct")?.value) || 100));
          if (sharePct < 100) payload.personal_share_ratio = Number((sharePct / 100).toFixed(4));
          const commitEnd = $("man-commit-end")?.value || "";
          if (commitEnd) payload.commitment_end_date = commitEnd;
          const nextBill = $("man-next-bill-date")?.value || "";
          if (nextBill) payload.next_billing_date = nextBill;
          const phases = buildManualPhasesPayload();
          if (phases) payload.phases = phases;
        } else if (state.manualKind === "license") {
          payload.license_key = $("man-license-key").value; payload.license_scope = $("man-license-scope").value;
        } else if (state.manualKind === "hardware") {
          payload.warranty_end = $("man-warranty-end").value;
        } else if (state.manualKind === "reimbursable") {
          payload.reimburse_status = $("man-reimburse-status").value;
        }
        const prevIds = itemIdSet();
        const snap = await api("POST", "/api/manual-entry", payload);
        state.workspace = snap;
        closeManualModal();
        // 若当前筛选页签会隐藏新记的记录，自动切换到对应分类或全部
        if (state.activeNav === "assets" && state.collection !== "all") {
          const targetCol = state.manualKind === "general" ? "all" : state.manualKind;
          if (state.collection !== targetCol) state.collection = targetCol;
        }
        renderWorkspace();
        highlightNewItems(prevIds);
        showToast("记好了", "ok");
      } catch (err) { showToast(err.message, "error"); }
      finally { btn.disabled = false; }
    });

    // Clear demo & delete single item
    $("btn-clear-demo-pack").addEventListener("click", async () => {
      const btn = $("btn-clear-demo-pack"); btn.disabled = true; btn.textContent = "清除中…";
      try {
        const snap = await api("POST", "/api/clear-demo-pack", { today: localTodayStr() });
        state.workspace = snap; closeDrawer(); renderWorkspace();
        showToast(`已清除 ${snap.removed_count || 0} 条示例数据`, "ok");
      } catch (err) { showToast(err.message, "error"); }
      finally { btn.disabled = false; btn.textContent = "清除示例"; }
    });
    $("btn-ask-delete-item").addEventListener("click", () => { $("btn-ask-delete-item").classList.add("hidden"); $("delete-confirm-bar").classList.remove("hidden"); });
    $("btn-cancel-delete-item").addEventListener("click", () => { $("delete-confirm-bar").classList.add("hidden"); $("btn-ask-delete-item").classList.remove("hidden"); });
    $("btn-confirm-delete-item").addEventListener("click", async () => {
      if (!state.selectedSourceId) return;
      const btn = $("btn-confirm-delete-item"); btn.disabled = true; btn.textContent = "删除中…";
      try {
        const snap = await api("POST", "/api/sources/delete", { source_id: state.selectedSourceId, today: localTodayStr() });
        state.workspace = snap; closeDrawer(); renderWorkspace(); showToast("已删除", "ok");
      } catch (err) { showToast(err.message, "error"); }
      finally { btn.disabled = false; btn.textContent = "确认删除"; }
    });

    // Floating dock & collection pills
    document.querySelectorAll("[data-nav]").forEach((btn) => btn.addEventListener("click", () => navigateTo(btn.getAttribute("data-nav"))));
    document.querySelectorAll("[data-collection]").forEach((btn) => btn.addEventListener("click", () => {
      state.collection = btn.getAttribute("data-collection");
      if (state.workspace) renderAssetsPane(state.workspace);
    }));

    // Upload, lock, shutdown
    $("file-picker-input").addEventListener("change", (e) => { importFileList(e.target.files); e.target.value = ""; });
    $("folder-picker-input").addEventListener("change", (e) => { importFileList(e.target.files); e.target.value = ""; });
    $("btn-lock-vault").addEventListener("click", async () => {
      $("vault-popover").classList.add("hidden");
      try {
        await api("POST", "/api/vault/lock", {});
        resetVaultUiState();
        const info = await api("GET", "/api/bootstrap");
        renderRecentVaults(info.recent_vaults || []);
        await playVaultDoor(() => {
          showLobbyScreen();
          setLobbyTab("unlock");
          if ((info.recent_vaults || []).length) selectRecentVault(info.recent_vaults[0]);
        }, true);
        showToast("金库已锁好", "ok");
      } catch (err) {
        showToast(err.message || "锁定账本失败", "error");
      }
    });
    $("btn-shutdown-app").addEventListener("click", async () => {
      try { await api("POST", "/api/shutdown", {}); } catch (_) {}
      resetVaultUiState();
      try { sessionStorage.removeItem(TOKEN_STORE_KEY); } catch (_) {}
      document.body.innerHTML = `<div class="farewell"><div class="farewell-lock">${LOCK_ART}</div><h2>SubVault 已安全退出</h2><p>金库门已锁好，本地服务已停止，可以直接关闭这个页面。</p></div>`;
    });

    // Global drag & drop
    const overlay = $("global-drop-overlay");
    const isFileDrag = (e) => !state.internalDrag && Array.from(e.dataTransfer?.types || []).includes("Files");
    window.addEventListener("dragenter", (e) => { if ($("screen-workspace").classList.contains("hidden") || !isFileDrag(e)) return; e.preventDefault(); state.dragDepth += 1; overlay.classList.remove("hidden"); });
    window.addEventListener("dragover", (e) => { if ($("screen-workspace").classList.contains("hidden") || !isFileDrag(e)) return; e.preventDefault(); });
    window.addEventListener("dragleave", (e) => { if (!isFileDrag(e)) return; state.dragDepth = Math.max(0, state.dragDepth - 1); if (state.dragDepth === 0) overlay.classList.add("hidden"); });
    window.addEventListener("drop", async (e) => {
      if (!isFileDrag(e)) return;
      state.dragDepth = 0; overlay.classList.add("hidden");
      if ($("screen-workspace").classList.contains("hidden")) return;
      e.preventDefault();
      const origin = { x: e.clientX, y: e.clientY };
      const collected = await collectDroppedFiles(e.dataTransfer);
      enqueueImportBatch(collected.entries, origin, {
        skippedCompanion: collected.skippedCompanion,
        skippedSystem: collected.skippedSystem,
      });
    });

    // Tools
    document.querySelectorAll("[data-view-mode]").forEach((btn) => btn.addEventListener("click", () => { state.viewMode = btn.getAttribute("data-view-mode"); if (state.workspace) renderAssetsPane(state.workspace); }));
    $("filter-account").addEventListener("change", (e) => { state.accountFilter = e.target.value; if (state.workspace) renderAssetsPane(state.workspace); });
    $("sort-order").addEventListener("change", (e) => { state.sortOrder = e.target.value; if (state.workspace) renderAssetsPane(state.workspace); });
    $("search-box").addEventListener("input", (e) => { state.searchQuery = e.target.value; if (state.workspace) renderAssetsPane(state.workspace); });

    // Drawer
    $("btn-close-drawer").addEventListener("click", closeDrawer);
    $("drawer-backdrop").addEventListener("click", closeDrawer);
    document.querySelectorAll(".dtab").forEach((b) => b.addEventListener("click", () => switchDrawerTab(b.getAttribute("data-dtab"))));
    $("btn-toggle-text-view").addEventListener("click", () => {
      state.textViewActive = !state.textViewActive;
      $("evidence-text-box").classList.toggle("hidden", !state.textViewActive);
      $("btn-toggle-text-view").textContent = state.textViewActive ? "收起纯文本" : "查看纯文本";
    });
    $("csv-search").addEventListener("input", () => {
      $("csv-rows-container").dataset.csvLimit = "100";
      const it = (state.workspace?.items || []).find((i) => i.source_id === state.selectedSourceId);
      if (it) renderCsvRows(it);
    });
    $("chk-csv-expense-only").addEventListener("change", () => {
      $("csv-rows-container").dataset.csvLimit = "100";
      const it = (state.workspace?.items || []).find((i) => i.source_id === state.selectedSourceId);
      if (it) renderCsvRows(it);
    });
    $("csv-drawer-currency")?.addEventListener("change", (e) => {
      const it = (state.workspace?.items || []).find((i) => i.source_id === state.selectedSourceId);
      if (!it) return;
      const uiState = state.csvUiState.get(it.source_id) || { q: "", expOnly: true, limit: 100, defaultCurrency: "" };
      uiState.defaultCurrency = e.target.value || "";
      state.csvUiState.set(it.source_id, uiState);
      renderCsvRows(it);
    });
    document.querySelectorAll("[data-ed-kind]").forEach((b) => b.addEventListener("click", () => setEditAssetKind(b.getAttribute("data-ed-kind"), true)));
    $("ed-cycle")?.addEventListener("change", () => {
      $("ed-custom-cadence")?.classList.toggle("hidden", $("ed-cycle").value !== "custom");
      updateEditPhasesPreview();
    });
    $("ed-sub-status")?.addEventListener("change", () => {
      $("ed-cancel-date-wrap")?.classList.toggle("hidden", !["cancel_at_period_end", "cancelled"].includes($("ed-sub-status").value));
    });
    ["ed-cadence-count", "ed-cadence-unit", "ed-share-pct", "ed-bill-date", "ed-currency"].forEach((id) => {
      $(id)?.addEventListener("input", updateEditPhasesPreview);
      $(id)?.addEventListener("change", updateEditPhasesPreview);
    });
    ["ed-period-start", "ed-period-end"].forEach((id) => {
      $(id)?.addEventListener("input", () => { state.editClearPeriod = false; syncEditPeriodSummary(); });
      $(id)?.addEventListener("change", () => { state.editClearPeriod = false; syncEditPeriodSummary(); });
    });
    $("btn-ed-auto-period")?.addEventListener("click", () => {
      const start = $("ed-period-start").value || $("ed-bill-date").value || localTodayStr();
      const spec = cycleSpecFromBillingCycle($("ed-cycle").value, $("ed-cadence-unit")?.value, $("ed-cadence-count")?.value) || { unit: "month", count: 1 };
      const end = addDaysIso(shiftCadence(start, spec.unit, spec.count, 1), -1);
      $("ed-period-start").value = start;
      $("ed-period-end").value = end;
      state.editClearPeriod = false;
      syncEditPeriodSummary();
    });
    $("btn-ed-clear-period")?.addEventListener("click", () => {
      $("ed-period-start").value = "";
      $("ed-period-end").value = "";
      state.editClearPeriod = true;
      syncEditPeriodSummary();
      showToast("已标记清空覆盖期，点击「保存修改」后生效", "info");
    });
    $("btn-ed-add-phase")?.addEventListener("click", () => {
      const cur = $("ed-currency")?.value || "CNY";
      const curAmt = sanitizeAmountInput($("ed-amount")?.value || "");
      if (!state.editPhases.length) {
        state.editPhases.push(
          { phase_kind: "promo", amount_text: curAmt || "15.00", currency: cur, starts_on: $("ed-bill-date")?.value || localTodayStr(), ends_on: "", cycle_count: 3 },
          { phase_kind: "regular", amount_text: "", currency: cur, starts_on: "", ends_on: "", cycle_count: null },
        );
      } else {
        state.editPhases.push({ phase_kind: "scheduled", amount_text: curAmt || "", currency: cur, starts_on: "", ends_on: "", cycle_count: null });
      }
      renderEditPhasesList();
    });
    ["ed-bill-date", "ed-warranty-end", "ed-amount", "ed-currency"].forEach((id) => { $(id).addEventListener("input", updateEditHardwareMetrics); $(id).addEventListener("change", updateEditHardwareMetrics); });
    $("btn-ed-toggle-key").addEventListener("click", () => { const inp = $("ed-license-key"), show = inp.type === "password"; inp.type = show ? "text" : "password"; $("btn-ed-toggle-key").textContent = show ? "隐藏" : "显示"; });
    $("btn-ed-copy-key").addEventListener("click", () => { const v = $("ed-license-key").value.trim(); if (!v) { showToast("尚未填写密钥", "error"); return; } copyLicenseKey($("ed-vendor").value, v); });

    $("form-edit-item").addEventListener("submit", async (e) => {
      e.preventDefault();
      if (!state.selectedSourceId) return;
      const cleanedAmt = sanitizeAmountInput($("ed-amount").value);
      $("ed-amount").value = cleanedAmt;
      const curItem = (state.workspace?.items || []).find((i) => i.source_id === state.selectedSourceId);
      const curSub = subscriptionOfItem(curItem);
      const btn = $("btn-save-item"); btn.disabled = true; btn.textContent = "保存中…";
      let saved = false;
      try {
        const srcPayload = {
          source_id: state.selectedSourceId, vendor: $("ed-vendor").value, plan_name: $("ed-plan").value, account_label: $("ed-account").value,
          billing_cycle: $("ed-cycle").value, currency: $("ed-currency").value, amount_text: cleanedAmt, category: $("ed-category").value,
          bill_date: $("ed-bill-date").value, period_start: $("ed-period-start").value, period_end: $("ed-period-end").value, notes: $("ed-notes").value,
          asset_kind: state.editKind, warranty_end: $("ed-warranty-end").value, license_scope: $("ed-license-scope").value, reimburse_status: $("ed-reimburse-status").value,
          clear_period: Boolean(state.editClearPeriod),
          is_addon_or_prorated: Boolean($("ed-is-addon")?.checked),
          today: localTodayStr(),
        };
        if (curSub?.subscription_id && state.editKind === "subscription") srcPayload.subscription_id = curSub.subscription_id;
        if (state.editKind === "license") srcPayload.license_key = $("ed-license-key").value;
        let snap = await api("POST", "/api/sources/save", srcPayload);

        // 若为周期订阅，调用一等订阅保存接口同步计划、状态与阶段定价（零拆票）
        if (state.editKind === "subscription") {
          const cyc = $("ed-cycle").value;
          const spec = cycleSpecFromBillingCycle(cyc, $("ed-cadence-unit")?.value, $("ed-cadence-count")?.value);
          const cur = $("ed-currency").value || "CNY";
          const sharePct = Math.max(1, Math.min(100, Number($("ed-share-pct")?.value) || 100));
          const cleanedPhases = (state.editPhases || [])
            .map((p) => {
              const amt = sanitizeAmountInput(p.amount_text);
              if (!amt) return null;
              return {
                phase_kind: p.phase_kind || "regular",
                amount_text: amt,
                currency: p.currency || cur,
                ...(p.starts_on ? { starts_on: p.starts_on } : {}),
                ...(p.ends_on ? { ends_on: p.ends_on } : {}),
                ...(p.cycle_count > 0 ? { cycle_count: Number(p.cycle_count) } : {}),
              };
            })
            .filter(Boolean);
          const linkedIds = Array.from(new Set([...(curSub?.linked_source_ids || []), state.selectedSourceId]));
          const anchorDate = linkedIds.length <= 1
            ? ($("ed-bill-date").value || curSub?.anchor_date || "")
            : (curSub?.anchor_date || $("ed-bill-date").value || "");
          const subPayload = {
            ...(curSub?.subscription_id ? { subscription_id: curSub.subscription_id } : {}),
            vendor: $("ed-vendor").value || curItem?.display_name || "未命名订阅",
            plan_name: $("ed-plan").value || "",
            account_label: $("ed-account").value || "",
            category: $("ed-category").value || "",
            billing_cycle: cyc === "unknown" || cyc === "one_time" ? "monthly" : cyc,
            ...(spec ? { cadence_unit: spec.unit, cadence_count: spec.count } : {}),
            auto_renew: $("ed-auto-renew")?.value !== "0",
            lifecycle_status: $("ed-sub-status")?.value || "active",
            cancel_effective_date: $("ed-cancel-date")?.value || "",
            commitment_end_date: $("ed-commit-end")?.value || "",
            ...(anchorDate ? { anchor_date: anchorDate } : {}),
            next_billing_date: $("ed-next-bill-date")?.value || "",
            personal_share_ratio: Number((sharePct / 100).toFixed(4)),
            notes: $("ed-notes").value || "",
            link_source_ids: linkedIds,
            sync_linked_annotations: true,
            today: localTodayStr(),
          };
          if (cleanedPhases.length) {
            subPayload.phases = cleanedPhases;
          } else if (cleanedAmt) {
            subPayload.phases = [{ phase_kind: subPayload.lifecycle_status === "trial" ? "trial" : "regular", amount_text: cleanedAmt, currency: cur }];
          }
          snap = await api("POST", "/api/subscriptions/save", subPayload);
        }

        state.editClearPeriod = false;
        state.workspace = snap;
        renderWorkspace();
        const ref = (snap.items || []).find((i) => i.source_id === state.selectedSourceId);
        if (ref) renderDrawer(ref);
        saved = true;
        flashButtonSuccess(btn, "已保存", "保存修改");
        showToast("已保存修改", "ok");
      } catch (err) { showToast(err.message, "error"); }
      finally { if (!saved) { btn.disabled = false; btn.textContent = "保存修改"; } }
    });

    // Redact & Exports
    $("btn-run-redact").addEventListener("click", () => runSourceRedaction());
    $("redact-custom-terms")?.addEventListener("keydown", (e) => {
      if (e.key === "Enter") {
        e.preventDefault();
        runSourceRedaction({ preserveScroll: true });
      }
    });
    $("redact-custom-terms")?.addEventListener("input", renderRedactTermChips);
    $("redact-term-chips")?.addEventListener("click", (e) => {
      const clearBtn = e.target.closest("#btn-redact-clear-terms");
      if (clearBtn) {
        $("redact-custom-terms").value = "";
        renderRedactTermChips();
        runSourceRedaction({ preserveScroll: true });
        return;
      }
      const remBtn = e.target.closest("[data-remove-redact-term]");
      if (remBtn) {
        const idx = Number(remBtn.getAttribute("data-remove-redact-term"));
        const list = parseCustomRedactTerms();
        if (idx >= 0 && idx < list.length) {
          list.splice(idx, 1);
          $("redact-custom-terms").value = list.join(", ");
          renderRedactTermChips();
          runSourceRedaction({ preserveScroll: true });
        }
      }
    });
    document.querySelectorAll("[data-redact-mode]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const m = btn.getAttribute("data-redact-mode") || "text";
        if (m === "visual" && !state.lastRedactedHtml) return;
        state.redactViewMode = m;
        renderRedactView();
      });
    });
    $("chk-redact-untouched")?.addEventListener("change", (e) => {
      state.redactUntouchedOnly = Boolean(e.target.checked);
      if (state.redactViewMode === "text") renderRedactHighlightedText();
    });
    $("btn-redact-add-sel")?.addEventListener("mousedown", (e) => e.preventDefault());
    $("btn-redact-add-sel")?.addEventListener("click", () => {
      addCustomRedactTerm(getActiveRedactSelectionText());
    });
    $("btn-redact-pop-hide")?.addEventListener("mousedown", (e) => e.preventDefault());
    $("btn-redact-pop-hide")?.addEventListener("click", () => {
      addCustomRedactTerm(state.pendingRedactSelection);
    });
    $("btn-redact-pop-close")?.addEventListener("click", hideRedactSelectionPopover);
    const redactTextWrap = $("redact-text-wrap");
    if (redactTextWrap) {
      const checkTextSel = () => setTimeout(() => inspectRedactSelection(window, redactTextWrap, null), 10);
      redactTextWrap.addEventListener("mouseup", checkTextSel);
      redactTextWrap.addEventListener("keyup", checkTextSel);
      redactTextWrap.addEventListener("scroll", hideRedactSelectionPopoverOnScroll, { passive: true });
    }
    $("detail-drawer")?.addEventListener("scroll", hideRedactSelectionPopoverOnScroll, { passive: true });
    document.addEventListener("mousedown", (e) => {
      const pop = $("redact-sel-popover");
      if (pop && !pop.classList.contains("hidden") && !pop.contains(e.target)) {
        if (!e.target.closest("#btn-redact-add-sel")) hideRedactSelectionPopover();
      }
    });
    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape") hideRedactSelectionPopover();
    });
    $("btn-copy-redact").addEventListener("click", async () => {
      try { await navigator.clipboard.writeText(state.lastRedactedText); showToast("脱敏文本已复制", "ok"); } catch (_) { showToast("请点下载 .txt", "error"); }
    });
    $("btn-dl-redact").addEventListener("click", () => downloadTextFile("subvault-redacted-template.txt", state.lastRedactedText));

    $("btn-dl-excel").addEventListener("click", () => downloadAuthedFile("/api/export/csv", "subvault-ledger.csv"));
    $("btn-dl-zip").addEventListener("click", () => {
      const enc = state.workspace?.vault?.encrypted;
      if (enc && !$("chk-zip-ack").checked) { showToast("请先勾选明文导出确认框", "error"); return; }
      downloadAuthedFile(`/api/export/zip${enc ? "?acknowledge_plaintext=yes" : ""}`, "subvault-exit-pack.zip");
    });
    $("btn-export-dir").addEventListener("click", async () => {
      const outDir = $("export-dir-path").value.trim(), enc = state.workspace?.vault?.encrypted, ack = $("chk-dir-ack").checked;
      const resBox = $("export-dir-result"); resBox.classList.add("hidden");
      if (!outDir) { showToast("请填写导出文件夹路径", "error"); return; }
      if (enc && !ack) { showToast("请先勾选明文导出确认框", "error"); return; }
      try {
        const res = await api("POST", "/api/export/package", { out_dir: outDir, acknowledge_plaintext: Boolean(ack) });
        const count = res.verification?.verified_files ?? "?";
        const reasonText = VERIFY_REASON_LABELS[res.verification?.reason] || res.verification?.reason || "请检查目录";
        resBox.className = res.verified ? "inline-banner" : "inline-banner error";
        resBox.textContent = res.verified ? `导出并校验通过：共核验 ${count} 个文件` : `已导出到 ${outDir}，但校验发现问题：${reasonText}`;
        resBox.classList.remove("hidden"); $("verify-dir-path").value = outDir;
      } catch (err) { resBox.className = "inline-banner error"; resBox.textContent = err.message; resBox.classList.remove("hidden"); }
    });
    $("btn-verify-dir").addEventListener("click", async () => {
      const dir = $("verify-dir-path").value.trim(), resBox = $("verify-dir-result"); resBox.classList.add("hidden");
      if (!dir) { showToast("请填写备份包目录路径", "error"); return; }
      try {
        const res = await api("POST", "/api/verify-package", { package_dir: dir });
        const count = res.report?.verified_files ?? "?";
        const defectCount = Array.isArray(res.report?.defects) ? res.report.defects.length : 0;
        const reasonText = VERIFY_REASON_LABELS[res.report?.reason] || res.report?.reason || "发现文件缺失或被修改";
        resBox.className = res.verified ? "inline-banner" : "inline-banner error";
        resBox.textContent = res.verified
          ? `校验通过：共 ${count} 个文件完整无篡改`
          : `校验未通过：${reasonText}${defectCount > 0 ? `（共 ${defectCount} 处异常）` : ""}`;
        resBox.classList.remove("hidden");
      } catch (err) { resBox.className = "inline-banner error"; resBox.textContent = err.message; resBox.classList.remove("hidden"); }
    });

    // Optional AI Assist configuration (loopback-first + explicit remote HTTPS opt-in)
    document.querySelectorAll("[data-ai-preset-url]").forEach((btn) => {
      btn.addEventListener("click", () => {
        if ($("ai-endpoint")) $("ai-endpoint").value = btn.getAttribute("data-ai-preset-url") || "";
        if ($("ai-model")) $("ai-model").value = btn.getAttribute("data-ai-preset-model") || "";
        syncAiRemoteConsentVisibility();
      });
    });
    $("ai-endpoint")?.addEventListener("input", syncAiRemoteConsentVisibility);
    $("btn-ai-clear-key")?.addEventListener("click", async () => {
      try {
        const res = await api("POST", "/api/ai/config", { clear_api_key: true });
        if (state.workspace) state.workspace.ai_config = res.ai_config;
        syncAiConfigUi(res.ai_config);
        showToast("已清除保存的 AI API Key", "ok");
      } catch (err) { showToast(err.message, "error"); }
    });
    $("btn-ai-test")?.addEventListener("click", async () => {
      const btn = $("btn-ai-test");
      const box = $("ai-config-result");
      box?.classList.add("hidden");
      btn.disabled = true; btn.textContent = "测试中…";
      try {
        const payload = {
          endpoint_url: $("ai-endpoint")?.value.trim() || "",
          model: $("ai-model")?.value.trim() || "",
          allow_remote: Boolean($("ai-allow-remote")?.checked),
        };
        const rawKey = $("ai-api-key")?.value.trim() || "";
        if (rawKey) payload.api_key = rawKey;
        const res = await api("POST", "/api/ai/test", payload);
        if (box) {
          box.className = "inline-banner";
          box.textContent = `连接成功：${res.is_loopback ? "本机模型" : "远程 HTTPS"} · ${res.model || payload.model}`;
          box.classList.remove("hidden");
        }
      } catch (err) {
        if (box) {
          box.className = "inline-banner error";
          box.textContent = err.message || "AI 服务连接失败";
          box.classList.remove("hidden");
        }
      } finally { btn.disabled = false; btn.textContent = "测试连接"; }
    });
    $("form-ai-config")?.addEventListener("submit", async (e) => {
      e.preventDefault();
      const btn = $("btn-ai-save");
      const box = $("ai-config-result");
      box?.classList.add("hidden");
      btn.disabled = true; btn.textContent = "保存中…";
      try {
        const payload = {
          enabled: Boolean($("ai-enabled")?.checked),
          endpoint_url: $("ai-endpoint")?.value.trim() || "",
          model: $("ai-model")?.value.trim() || "",
          allow_remote: Boolean($("ai-allow-remote")?.checked),
        };
        const rawKey = $("ai-api-key")?.value.trim() || "";
        if (rawKey) payload.api_key = rawKey;
        const res = await api("POST", "/api/ai/config", payload);
        if (state.workspace) state.workspace.ai_config = res.ai_config;
        syncAiConfigUi(res.ai_config);
        if (state.activeNav === "triage") renderTriagePane(state.workspace);
        if (box) {
          box.className = "inline-banner";
          box.textContent = res.ai_config?.enabled ? "AI 辅助配置已加密保存并启用" : "AI 辅助配置已保存（当前未开启）";
          box.classList.remove("hidden");
        }
        showToast("AI 配置已保存", "ok");
      } catch (err) {
        if (box) {
          box.className = "inline-banner error";
          box.textContent = err.message || "保存失败";
          box.classList.remove("hidden");
        }
      } finally { btn.disabled = false; btn.textContent = "保存 AI 配置"; }
    });
    $("form-rotate-pass").addEventListener("submit", async (e) => {
      e.preventDefault();
      const curCred = $("rotate-current-pass").value;
      const p1 = $("rotate-new-pass").value, p2 = $("rotate-new-pass-confirm").value, rot = $("chk-rotate-recovery").checked;
      if (!curCred.trim()) { showToast("请先输入当前主密码或离线恢复密钥", "error"); return; }
      if (p1.length < 6) { showToast("新密码至少需要 6 位字符", "error"); return; }
      if (p1 !== p2) { showToast("两次输入的新密码不一致", "error"); return; }
      const payload = { new_passphrase: p1, rotate_recovery_key: rot };
      if (/^svrk-/i.test(curCred.trim())) payload.recovery_key = curCred.trim();
      else payload.current_passphrase = curCred;
      try {
        const res = await api("POST", "/api/vault/rotate-passphrase", payload);
        $("rotate-current-pass").value = "";
        $("rotate-new-pass").value = ""; $("rotate-new-pass-confirm").value = ""; $("chk-rotate-recovery").checked = false;
        if (res.recovery_key) openRecoveryModal(res.recovery_key, () => showToast("主密码与恢复密钥已更新", "ok"));
        else showToast("主密码已更新", "ok");
      } catch (err) { showToast(err.message, "error"); }
    });
  }

