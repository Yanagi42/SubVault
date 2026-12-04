  // --- View E: Security & Dedup Attention ---
  function isLoopbackAiUrl(rawUrl) {
    const s = String(rawUrl || "").trim().toLowerCase();
    if (!s) return true;
    const m = s.match(/^https?:\/\/(\[[^\]]+\]|[^/:]+)/);
    if (!m) return false;
    const host = m[1].replace(/^\[|\]$/g, "");
    return host === "localhost" || host === "::1" || host === "127.0.0.1" || host.startsWith("127.");
  }

  function syncAiRemoteConsentVisibility() {
    const url = $("ai-endpoint")?.value || "";
    const isLocal = isLoopbackAiUrl(url);
    $("ai-remote-consent-row")?.classList.toggle("hidden", isLocal);
  }

  function syncAiConfigUi(aiCfg) {
    const cfg = aiCfg || {
      enabled: false,
      endpoint_url: "http://127.0.0.1:11434/v1/chat/completions",
      model: "qwen2.5:3b",
      allow_remote: false,
      has_api_key: false,
      is_loopback: true,
    };
    if ($("ai-enabled")) $("ai-enabled").checked = Boolean(cfg.enabled);
    if ($("ai-endpoint") && document.activeElement !== $("ai-endpoint")) {
      $("ai-endpoint").value = cfg.endpoint_url || "http://127.0.0.1:11434/v1/chat/completions";
    }
    if ($("ai-model") && document.activeElement !== $("ai-model")) {
      $("ai-model").value = cfg.model || "qwen2.5:3b";
    }
    if ($("ai-allow-remote")) $("ai-allow-remote").checked = Boolean(cfg.allow_remote);
    if ($("ai-api-key") && document.activeElement !== $("ai-api-key")) {
      $("ai-api-key").value = "";
      $("ai-api-key").placeholder = cfg.has_api_key ? "已加密保存（留空保持不变，输入新值可覆盖）" : "留空表示不修改或无需密钥";
    }
    $("btn-ai-clear-key")?.classList.toggle("hidden", !cfg.has_api_key);
    const pill = $("ai-status-pill");
    if (pill) {
      if (!cfg.enabled) {
        pill.className = "micro-pill slate";
        pill.textContent = "未开启";
      } else if (cfg.is_loopback) {
        pill.className = "micro-pill green";
        pill.textContent = "本机 AI 已启用";
      } else {
        pill.className = "micro-pill amber";
        pill.textContent = "远程 HTTPS 已启用";
      }
    }
    syncAiRemoteConsentVisibility();
  }

  function renderSecurityAttention(ws) {
    const wrap = $("security-attention-wrap");
    const items = ws.items || [];
    const { needs, dups } = getSecurityAttentionBuckets(ws);
    const corrupted = items.filter((i) => i.object_intact === false);

    const corruptedHtml = corrupted.length
      ? `
        <div class="folio-card pad-24 stack-12" style="border-color:var(--rose-border);background:var(--rose-bg)">
          <div style="display:flex;align-items:center;justify-content:space-between"><h3 class="folio-h3" style="color:var(--rose)">原件完整性异常（需立即核对）</h3><span class="micro-pill rose">${corrupted.length}</span></div>
          <div class="stack-8">${corrupted.map((it) => `
            <div class="attn-row">
              <div>
                <div style="font-weight:700;color:var(--rose)">${esc(it.annotation?.vendor || it.display_name)}</div>
                <div style="font-size:12px;color:var(--ink-2)">原件文件缺失或 SHA-256 校验失败 · ${esc(it.display_name)}</div>
              </div>
              <button type="button" class="btn btn-rose btn-sm" data-open-sid="${esc(it.source_id)}">查看原件</button>
            </div>
          `).join("")}</div>
        </div>
      `
      : "";

    const needsHtml = !needs.length ? `<p class="folio-p">目前没有待补充或金额有歧义的文件。</p>` : `<div class="stack-8">${needs.map((it) => {
      const conflicts = getConflictFlags(it);
      const reasonText = describeExtractionReason(it);
      const fallbackDesc = conflicts.hasPeriodConflict && !conflicts.hasAmountConflict
        ? "存在多个候选服务周期，需要确认"
        : conflicts.hasAnyConflict ? "存在多个候选金额，需要确认"
        : isActiveCreditWarning(it) ? "疑似退款或未支付订单"
        : "扫描件或截图，点击补充信息";
      return `
      <div class="attn-row">
        <div>
          <div style="font-weight:700">${esc(it.annotation?.vendor || it.display_name)}</div>
          <div style="font-size:12px;color:var(--ink-3)">${esc(reasonText || fallbackDesc)}</div>
        </div>
        <button type="button" class="btn btn-soft btn-sm" data-open-sid="${esc(it.source_id)}">核对</button>
      </div>
    `;
    }).join("")}</div>`;

    const dupsHtml = !dups.length ? `<p class="folio-p">目前没有重复导入的文件。同一份文件改名后再导入，也会自动跳过。</p>` : `<div class="stack-8">${dups.map((it) => `
      <div class="attn-row">
        <div>
          <div style="font-weight:700">${esc(it.annotation?.vendor || it.display_name)}</div>
          <div style="font-size:12px;color:var(--ink-3)">共导入 ${it.occurrence_count} 次，跳过重复 ${it.duplicate_hits} 次 · ${esc((it.occurrences || []).map((o) => o.display_name).join("、"))}</div>
        </div>
        <button type="button" class="btn btn-soft btn-sm" data-open-sid="${esc(it.source_id)}">查看</button>
      </div>
    `).join("")}</div>`;

    wrap.innerHTML = `
      ${corruptedHtml}
      <div class="sec-grid-2">
        <div class="folio-card pad-24 stack-12">
          <div style="display:flex;align-items:center;justify-content:space-between"><h3 class="folio-h3">待核对文件</h3><span class="micro-pill ${needs.length ? "amber" : "slate"}">${needs.length}</span></div>
          ${needsHtml}
        </div>
        <div class="folio-card pad-24 stack-12">
          <div style="display:flex;align-items:center;justify-content:space-between"><h3 class="folio-h3">重复导入记录</h3><span class="micro-pill ${dups.length ? "green" : "slate"}">${dups.length}</span></div>
          ${dupsHtml}
        </div>
      </div>
    `;
    assignStagger(wrap);
    wrap.querySelectorAll("[data-open-sid]").forEach((btn) => btn.addEventListener("click", () => {
      const found = items.find((i) => i.source_id === btn.getAttribute("data-open-sid"));
      if (found) openDrawer(found);
    }));
  }

