  function getVisiblePreviewItems(accId) {
    const ms = mailState();
    const id = accId || ms.selectedAccountId;
    const all = ms.previewByAccount.get(id)?.items || [];
    const q = String(ms.filterTextByAccount.get(id) || "").trim().toLowerCase();
    const hideSynced = Boolean(ms.hideSyncedByAccount.get(id));
    return all.filter((it) => {
      if (hideSynced && it.already_synced) return false;
      if (q) {
        const hay = `${it.from || ""} ${it.subject || ""} ${it.date_iso || ""} ${it.internal_date || ""}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });
  }

  function renderMailChecklistTableHtml() {
    const ms = mailState();
    const accId = ms.selectedAccountId;
    const preview = ms.previewByAccount.get(accId);
    const selSet = getSelectedUidsFor(accId);
    const visible = getVisiblePreviewItems(accId);
    if (!visible.length) {
      return `<div class="mail-empty-inline">${preview?.items?.length ? "当前筛选条件下没有匹配的邮件，试试清空搜索或关闭「隐藏已同步」。" : "未检索到符合条件的邮件，可以放宽时间范围或调整搜索关键词。"}</div>`;
    }
    const selectableVis = visible.filter((it) => !(Number(it.size_bytes) > MAIL_MAX_BYTES));
    const allVisChecked = selectableVis.length > 0 && selectableVis.every((it) => selSet.has(Number(it.uid)));
    const rowsHtml = visible.map((it) => {
      const uid = Number(it.uid);
      const oversized = Number(it.size_bytes) > MAIL_MAX_BYTES;
      const checked = !oversized && selSet.has(uid);
      const cls = [checked ? "is-selected" : "", it.already_synced ? "is-synced" : "", oversized ? "is-oversized" : ""].filter(Boolean).join(" ");
      const statusHtml = oversized
        ? `<span class="micro-pill amber" title="单封邮件超过 8 MiB 上限，已禁用勾选">超过 8 MiB</span>`
        : it.already_synced
          ? `<span class="micro-pill slate">已同步</span>`
          : it.bill_class === "non_bill_likely"
            ? `<span class="micro-pill slate" title="本地轻量分类器判断疑似非账单/通知邮件，默认未勾选">疑似非账单</span>`
            : `<span class="micro-pill green">新邮件</span>`;
      return `
        <tr class="${cls}" data-mail-row-uid="${uid}" data-mail-oversized="${oversized ? "1" : "0"}">
          <td class="mail-col-chk">
            <input type="checkbox" data-mail-chk-uid="${uid}" ${checked ? "checked" : ""} ${ms.syncing || ms.batchBusy || oversized ? "disabled" : ""} aria-label="选择邮件 ${esc(it.subject || "(无主题)")}">
          </td>
          <td class="mail-col-from sensitive" title="${esc(it.from || "")}">${esc(it.from || "未知发件人")}</td>
          <td class="mail-col-subj">
            <div class="mail-subj-line">
              <span class="mail-subj-text" title="${esc(it.subject || "(无主题)")}">${esc(it.subject || "（无主题）")}</span>
              ${it.has_pdf_attachment ? `<span class="micro-pill blue" title="检测到 PDF 附件">PDF</span>` : ""}
            </div>
          </td>
          <td class="mail-col-date num">${esc(formatMailDate(it))}</td>
          <td class="mail-col-size num right">${esc(formatBytes(Number(it.size_bytes || 0)))}</td>
          <td class="mail-col-status">${statusHtml}</td>
        </tr>
      `;
    }).join("");

    return `
      <div class="mail-table-scroll">
        <table class="mail-check-table">
          <thead>
            <tr>
              <th class="mail-col-chk">
                <input type="checkbox" id="mail-chk-all-vis" ${allVisChecked ? "checked" : ""} ${ms.syncing || ms.batchBusy || !selectableVis.length ? "disabled" : ""} aria-label="全选当前可同步列表">
              </th>
              <th>发件人</th>
              <th>主题</th>
              <th>日期</th>
              <th class="right">大小</th>
              <th>状态</th>
            </tr>
          </thead>
          <tbody>${rowsHtml}</tbody>
        </table>
      </div>
    `;
  }

  function renderMailSyncBarHtml() {
    const ms = mailState();
    const acc = getSelectedMailAccount();
    const accId = acc?.account_id || "";
    const cfg = getAccountPullConfig(acc);
    const selSet = getSelectedUidsFor(accId);
    const items = ms.previewByAccount.get(accId)?.items || [];
    let selCount = 0;
    let selPdfCount = 0;
    for (const it of items) {
      if (Number(it.size_bytes) > MAIL_MAX_BYTES) continue;
      if (selSet.has(Number(it.uid))) {
        selCount += 1;
        if (it.has_pdf_attachment) selPdfCount += 1;
      }
    }
    const infoText = ms.syncing
      ? `<span class="dial-spin" aria-hidden="true"></span>正在只读拉取并加密入库 <strong>${selCount}</strong> 封邮件${cfg.pullExtractPdf ? "（含自动提取 PDF 发票附件）" : ""}…`
      : selCount > 0
        ? `已选中 <strong>${selCount}</strong> 封邮件${selPdfCount > 0 ? `（含 <strong>${selPdfCount}</strong> 封带 PDF 附件）` : ""} · 原文按 SHA-256 去重后本地存证`
        : `请勾选至少 1 封邮件后开始同步`;

    return `
      <div class="mail-sync-info">${infoText}</div>
      <button type="button" id="btn-mail-sync" class="btn btn-ink btn-sm" ${selCount === 0 || ms.syncing || ms.previewing || ms.batchBusy ? "disabled" : ""}>
        ${ms.syncing ? `<span class="dial-spin" aria-hidden="true"></span>同步中…` : `同步选中邮件 (${selCount} 封)`}
      </button>
    `;
  }

  function bindMailChecklistEvents(pane) {
    const ms = mailState();
    const accId = ms.selectedAccountId;
    const selSet = getSelectedUidsFor(accId);
    const allChk = $("mail-chk-all-vis");
    if (allChk) {
      allChk.addEventListener("change", () => {
        const visible = getVisiblePreviewItems(accId).filter((it) => !(Number(it.size_bytes) > MAIL_MAX_BYTES));
        if (allChk.checked) {
          visible.forEach((it) => selSet.add(Number(it.uid)));
        } else {
          visible.forEach((it) => selSet.delete(Number(it.uid)));
        }
        updateMailChecklistPartial(pane);
      });
    }
    pane.querySelectorAll("[data-mail-row-uid]").forEach((tr) => {
      tr.addEventListener("click", (e) => {
        if (ms.syncing || ms.batchBusy || tr.getAttribute("data-mail-oversized") === "1") return;
        if (window.getSelection && window.getSelection().toString().trim()) return;
        const uid = Number(tr.getAttribute("data-mail-row-uid"));
        if (e.target.matches('input[type="checkbox"]')) {
          if (e.target.checked) selSet.add(uid);
          else selSet.delete(uid);
        } else {
          if (selSet.has(uid)) selSet.delete(uid);
          else selSet.add(uid);
        }
        updateMailChecklistPartial(pane);
      });
    });
    $("btn-mail-sync")?.addEventListener("click", runMailSync);
  }

  function updateMailChecklistPartial(pane) {
    const tblWrap = $("mail-checklist-table-wrap");
    const syncBar = $("mail-sync-bar");
    if (tblWrap) tblWrap.innerHTML = renderMailChecklistTableHtml();
    if (syncBar) syncBar.innerHTML = renderMailSyncBarHtml();
    bindMailChecklistEvents(pane);
  }

  function renderMailResultCardHtml(res) {
    if (!res) return "";
    const triageCount = state.workspace ? getTriageQueue(state.workspace).length : 0;
    const summaryLine = `新入库 ${res.synced_count} 封邮件 · 自动提取 ${res.pdf_attachment_count} 份 PDF 附件 · 重复跳过 ${res.reused_count + res.skipped_count} · 失败 ${res.failed_count}`;
    const entries = Array.isArray(res.entries) ? res.entries : [];
    const entryRows = entries.map((e) => {
      const isErr = Boolean(e.ok === false || e.status === "failed" || e.error);
      const isReused = Boolean(e.reused || e.status === "reused");
      const isSkipped = Boolean(e.skipped || e.status === "skipped");
      const title = e.subject || e.filename || e.display_name || (e.uid ? `邮件 UID #${e.uid}` : "同步条目");
      const kindLbl = e.kind === "pdf_attachment" || e.type === "pdf_attachment" ? "PDF 附件" : "邮件";
      const subParts = [];
      if (e.uid) subParts.push(`UID ${e.uid}`);
      if (Number(e.pdf_count || 0) > 0) subParts.push(`提取 ${e.pdf_count} 份 PDF`);
      if (e.message || e.error || e.reason) subParts.push(e.message || e.error || e.reason);
      else if (isReused) subParts.push("与账本已有原件 SHA-256 一致，已自动去重");
      else if (isSkipped) subParts.push("已跳过");
      else subParts.push("已加密存证并完成本地提取");

      const statusPill = isErr
        ? `<span class="micro-pill rose">失败</span>`
        : isReused
          ? `<span class="micro-pill slate">重复跳过</span>`
          : isSkipped
            ? `<span class="micro-pill slate">已跳过</span>`
            : `<span class="micro-pill ${kindLbl === "PDF 附件" ? "blue" : "green"}">${kindLbl}已入库</span>`;

      const openBtn = e.source_id && (state.workspace?.items || []).some((it) => it.source_id === e.source_id)
        ? `<button type="button" class="btn btn-ghost btn-sm" data-mail-open-sid="${esc(e.source_id)}">查看</button>`
        : "";

      return `
        <li class="mail-entry-row ${isErr ? "err" : ""}">
          <div class="mail-entry-main">
            <span class="mail-entry-title sensitive">${esc(title)}</span>
            <span class="mail-entry-sub">${esc(subParts.join(" · "))}</span>
          </div>
          <div class="btn-row" style="flex-shrink:0">
            ${statusPill}
            ${openBtn}
          </div>
        </li>
      `;
    }).join("");

    return `
      <div id="mail-inline-result-anchor" class="folio-card pad-24 stack-12 mail-result-card mail-inline-result ${res.failed_count > 0 ? "has-errors" : ""}">
        <div class="mail-result-head">
          <div class="stack-8" style="gap:6px">
            <div class="mail-result-line">${esc(summaryLine)}</div>
            <div class="mail-result-pills">
              <span class="micro-pill green">新入库 ${res.synced_count} 封邮件</span>
              <span class="micro-pill blue">自动提取 ${res.pdf_attachment_count} 份 PDF 附件</span>
              <span class="micro-pill slate">重复跳过 ${res.reused_count + res.skipped_count}</span>
              ${res.failed_count > 0 ? `<span class="micro-pill rose">失败 ${res.failed_count}</span>` : `<span class="micro-pill slate">失败 0</span>`}
            </div>
          </div>
          <div class="btn-row">
            <button type="button" id="btn-mail-go-assets" class="btn btn-ink btn-sm">查看账本</button>
            <button type="button" id="btn-mail-go-triage" class="btn btn-soft btn-sm">去待整理${triageCount > 0 ? ` (${triageCount})` : ""}</button>
          </div>
        </div>
        ${entries.length ? `
          <details class="isum-details" ${res.failed_count > 0 ? "open" : ""}>
            <summary>查看同步明细（共 ${entries.length} 项）</summary>
            <ul class="mail-entries-list">${entryRows}</ul>
          </details>
        ` : ""}
      </div>
    `;
  }

  function renderMailboxSelectHtml(id, currentVal, mailboxesInfo, customMode, disabled) {
    const list = mailboxesInfo.list || [];
    const cur = String(currentVal || "INBOX").trim() || "INBOX";
    const inList = list.some((m) => m.name === cur);
    const opts = [];
    if (!inList && cur && !customMode) {
      opts.push(`<option value="${esc(cur)}" selected>${esc(cur)}（当前设定）</option>`);
    }
    for (const mb of list) {
      const sel = !customMode && mb.name === cur ? "selected" : "";
      const dis = mb.selectable === false ? "disabled" : "";
      opts.push(`<option value="${esc(mb.name)}" ${sel} ${dis}>${esc(formatMailboxOptionLabel(mb))}</option>`);
    }
    opts.push(`<option value="__custom__" ${customMode ? "selected" : ""}>手动输入其他文件夹 / 标签…</option>`);

    return `
      <select id="${esc(id)}" ${disabled ? "disabled" : ""}>${opts.join("")}</select>
      ${customMode ? `<input id="${esc(id)}-custom" type="text" value="${esc(cur)}" placeholder="输入文件夹或 Gmail 标签名，如 SubVault 或 账单" style="margin-top:6px" ${disabled ? "disabled" : ""}>` : ""}
    `;
  }

  function renderMailPane() {
    const pane = $("pane-mail");
    if (!pane) return;
    const ms = mailState();
    const prot = getMailProtection();
    const presets = getMailPresets();
    const selectedAcc = getSelectedMailAccount();
    const globalBusy = ms.previewing || ms.syncing || ms.batchBusy;

    if (state.mailSyncSupported === false) {
      pane.innerHTML = `
        <div class="page-intro">
          <h2>邮箱同步</h2>
          <p>当前后端版本未启用邮箱同步模块。</p>
        </div>
      `;
      return;
    }

    const trustBannerHtml = `
      <div class="mail-trust-banner">
        <div class="mail-trust-left">
          <div class="mail-trust-ico" aria-hidden="true">${ICO.shield}</div>
          <div>
            <div class="mail-trust-title">本机直连 · 协议层只读</div>
            <div class="mail-trust-desc">仅在你手动点击时短暂连接目标邮箱，不经过第三方服务器，不改已读、不删邮件、不能发信。</div>
          </div>
        </div>
        <div class="mail-trust-tags" aria-hidden="true">
          <span class="mail-proto-pill">IMAP EXAMINE</span>
          <span class="mail-proto-pill">BODY.PEEK[]</span>
        </div>
      </div>
    `;

    // 1. Saved Accounts Section + Multi-Account Batch Bar (>= 2 accounts)
    let accountsSectionHtml = "";
    if (ms.accounts.length > 0) {
      const cardsHtml = ms.accounts.map((acc) => {
        const active = acc.account_id === ms.selectedAccountId;
        const pInfo = getPresetById(acc.provider);
        const lastTime = formatMailSyncTime(acc.last_sync_at);
        const lastMeta = lastTime
          ? `上次同步 ${lastTime}${acc.last_sync_summary ? ` · ${acc.last_sync_summary}` : ""}`
          : "尚未同步";
        const bStat = ms.batchStatusByAccount.get(acc.account_id);
        const errHint = ms.previewErrorByAccount.get(acc.account_id) || ms.syncErrorByAccount.get(acc.account_id);
        const statusBadge = bStat
          ? `<span class="mail-acc-status ${esc(bStat.cls)}">${esc(bStat.text)}</span>`
          : errHint
            ? `<span class="mail-acc-status err" title="${esc(errHint)}">上次异常</span>`
            : "";
        return `
          <button type="button" class="mail-account-card ${active ? "active" : ""}" data-mail-select-acc="${esc(acc.account_id)}">
            <div class="mail-acc-top">
              <span class="mail-acc-label">${esc(acc.label || acc.username)}</span>
              <span class="mail-acc-badges">
                ${acc.enabled === false ? `<span class="micro-pill slate">已停用批量</span>` : ""}
                <span class="micro-pill ${active ? "blue" : "slate"}">${esc(pInfo.short)}</span>
              </span>
            </div>
            <div class="mail-acc-email sensitive">${esc(acc.username)}${acc.default_account_label ? ` · 归属：${esc(acc.default_account_label)}` : ""}</div>
            <div class="mail-acc-meta">
              <span class="mail-acc-meta-text" title="${esc(lastMeta)}">${esc(lastMeta)}</span>
              <span class="mail-acc-badges">
                ${statusBadge}
                <span class="micro-pill ${acc.has_saved_secret ? "green" : "amber"}">${acc.has_saved_secret ? "已存授权码" : "临时输入"}</span>
              </span>
            </div>
          </button>
        `;
      }).join("");

      const enabledCount = ms.accounts.filter((a) => a.enabled !== false).length;
      const batchBarHtml = ms.accounts.length >= 2
        ? `
          <div class="mail-batch-bar">
            <span class="mail-batch-info">${ms.batchBusy ? `<span class="dial-spin" aria-hidden="true"></span>正在顺序${ms.batchMode === "preview" ? "预览" : "同步"} ${enabledCount} 个启用邮箱…` : `已绑定 <strong>${ms.accounts.length}</strong> 个邮箱（${enabledCount} 个参与一键同步）`}</span>
            <div class="btn-row">
              ${ms.batchBusy
                ? `<button type="button" id="btn-mail-batch-stop" class="btn btn-rose btn-sm">停止批量</button>`
                : `<button type="button" id="btn-mail-preview-all" class="btn btn-soft btn-sm" ${globalBusy || !enabledCount ? "disabled" : ""}>全部预览</button>
                   <button type="button" id="btn-mail-sync-all" class="btn btn-ink btn-sm" ${globalBusy || !enabledCount ? "disabled" : ""}>一键同步全部邮箱</button>`}
            </div>
          </div>
        `
        : "";

      const delConfirmHtml = selectedAcc && ms.deleteConfirmId === selectedAcc.account_id
        ? `
          <div class="delete-confirm">
            <span>确定删除「${esc(selectedAcc.label || selectedAcc.username)}」的连接配置吗？删除不会移除已导入账本的账单与原件。</span>
            <div class="btn-row">
              <button type="button" id="btn-mail-del-cancel" class="btn btn-ghost btn-sm">取消</button>
              <button type="button" id="btn-mail-del-confirm" class="btn btn-rose btn-sm">确认删除</button>
            </div>
          </div>
        `
        : "";

      accountsSectionHtml = `
        <div class="folio-card pad-24 stack-12">
          <div class="mail-accounts-head">
            <div>
              <h3 class="folio-h3">已保存的邮箱</h3>
              <p class="folio-p">可同时绑定个人与工作邮箱；点击卡片切换单箱预览，多邮箱支持一键全部同步。</p>
            </div>
            <button type="button" id="btn-mail-add-account" class="btn btn-soft btn-sm" ${globalBusy ? "disabled" : ""}>${ICO.plus} 添加邮箱</button>
          </div>
          ${batchBarHtml}
          <div class="mail-accounts-grid">${cardsHtml}</div>
          ${selectedAcc ? `
            <div class="mail-account-toolbar">
              <div class="mail-account-summary">
                当前服务器：<code>${esc(selectedAcc.host)}:${esc(selectedAcc.port)}</code> · 默认文件夹：<code>${esc(selectedAcc.mailbox || "INBOX")}</code>
                ${selectedAcc.default_account_label ? ` · 默认归属：<strong>${esc(selectedAcc.default_account_label)}</strong>` : ""}
                ${selectedAcc.proxy_url ? ` · 代理：<code>${esc(selectedAcc.proxy_url === "env" ? "环境变量" : selectedAcc.proxy_url)}</code>` : " · 直连"}
              </div>
              <div class="btn-row">
                <button type="button" id="btn-mail-edit-account" class="btn btn-soft btn-sm" ${globalBusy ? "disabled" : ""}>编辑配置</button>
                <button type="button" id="btn-mail-ask-delete" class="btn btn-ghost btn-sm" style="color:var(--rose)" ${globalBusy ? "disabled" : ""}>删除</button>
              </div>
            </div>
          ` : ""}
          ${delConfirmHtml}
        </div>
      `;
    }

    // 2. Configuration Form (Add / Edit) — when open, Pull panel collapses cleanly so page doesn't stack 2000px
    const isFormOpen = ms.showConfigForm || ms.accounts.length === 0;
    let configCardHtml = "";
    if (isFormOpen) {
      const f = ms.form;
      const preset = getPresetById(f.provider);
      const isEdit = Boolean(ms.editingAccountId);
      const isOAuthOnly = Boolean(preset.oauth_required);
      const formMbInfo = getCachedMailboxes(ms.editingAccountId || "__draft__", f.provider);
      const secretPlaceholder = isEdit && f.has_saved_secret
        ? "已加密保存，留空则保持不变"
        : (preset.secretHint || "粘贴 16 位应用专用密码 / 授权码（空格会自动去除）");
      const guideIsOpen = ms.detailsOpen.guide !== null ? ms.detailsOpen.guide : Boolean(preset.guideDefaultOpen);

      const presetChipsHtml = presets.map((p) => `
        <button type="button" class="tap-chip ${f.provider === p.id ? "active" : ""}" data-mail-preset="${esc(p.id)}" ${ms.testing || ms.saving ? "disabled" : ""}>${esc(p.label)}</button>
      `).join("");

      const serverFieldsHtml = `
        <div class="grid-2">
          <label class="field">
            <span>IMAP 服务器地址</span>
            <input id="mail-f-host" type="text" value="${esc(f.host)}" placeholder="例如 imap.gmail.com" autocomplete="off" ${ms.testing || ms.saving || isOAuthOnly ? "disabled" : ""}>
          </label>
          <label class="field">
            <span>TLS 端口</span>
            <input id="mail-f-port" type="number" min="1" max="65535" value="${esc(f.port)}" placeholder="993" ${ms.testing || ms.saving || isOAuthOnly ? "disabled" : ""}>
          </label>
        </div>
      `;

      const serverBlockHtml = f.provider === "custom"
        ? serverFieldsHtml
        : `
          <details id="mail-details-advanced" class="mail-advanced" ${ms.detailsOpen.advanced ? "open" : ""}>
            <summary>
              <span>IMAP 服务器与端口（预设已自动填入，点击可调整）</span>
              <span class="mail-advanced-val">${esc(f.host || "未填")}:${esc(f.port || "993")}</span>
            </summary>
            <div class="mail-advanced-body">${serverFieldsHtml}</div>
          </details>
        `;

      const defaultFiltersHtml = `
        <details id="mail-details-defaults" class="mail-advanced" ${ms.detailsOpen.defaults ? "open" : ""}>
          <summary>
            <span>默认同步筛选（范围、关键词与 PDF 附件）</span>
            <span class="mail-advanced-val">${f.default_days === 0 ? "不限天数" : `近 ${f.default_days} 天`} · ${f.extract_pdf_attachments ? "自动提 PDF" : "仅邮件"}</span>
          </summary>
          <div class="mail-advanced-body">
            <div class="field">
              <span>默认时间范围</span>
              <div class="chip-strip">
                ${MAIL_DAY_OPTIONS.map((opt) => `<button type="button" class="tap-chip ${f.default_days === opt.days ? "active" : ""}" data-mail-f-days="${opt.days}" ${ms.saving ? "disabled" : ""}>${esc(opt.label)}</button>`).join("")}
              </div>
            </div>
            <label class="field">
              <span>默认账单关键词（留空则按专属文件夹全量拉取）</span>
              <input id="mail-f-query" type="text" value="${esc(f.search_query)}" placeholder="${esc(DEFAULT_MAIL_SEARCH_QUERY)}" ${ms.saving ? "disabled" : ""}>
            </label>
            <label class="check-row">
              <input id="mail-f-extract-pdf" type="checkbox" ${f.extract_pdf_attachments ? "checked" : ""} ${ms.saving ? "disabled" : ""}>
              <span>默认自动提取邮件中的 PDF 发票附件</span>
            </label>
          </div>
        </details>
      `;

      const outlookBannerHtml = isOAuthOnly
        ? `<div class="mail-outlook-banner"><strong>需要 OAuth2 授权：</strong>${esc(preset.unsupported_notice || "Microsoft 已停用 Outlook / Microsoft 365 基础 IMAP 密码登录，当前纯 IMAP 模式无法直连。请按下方引导使用自动转发或手动拖入 .eml / PDF。")}</div>`
        : "";

      const osDiskWarningHtml = prot === "os-disk"
        ? `<div class="mail-osdisk-note">当前为系统盘免密模式，建议取消勾选并在每次同步时临时输入。</div>`
        : "";

      const testBannerHtml = ms.testStatus
        ? `<div class="inline-banner ${ms.testStatus.ok ? "" : "error"}">${esc(ms.testStatus.message)}</div>`
        : "";

      const dupBannerHtml = ms.duplicateConfirm
        ? `
          <div class="mail-dup-banner">
            <span>${esc(ms.formError || "该邮箱与文件夹配置已存在，建议直接编辑现有配置。")}</span>
            <button type="button" id="btn-mail-force-dup" class="btn btn-soft btn-xs" ${ms.saving ? "disabled" : ""}>仍要重复添加</button>
          </div>
        `
        : "";

      const formErrorHtml = ms.formError && !ms.duplicateConfirm
        ? `<div class="form-error">${esc(ms.formError)}</div>`
        : "";

      configCardHtml = `
        <div class="folio-card pad-24 stack-14">
          <div class="mail-card-head">
            <div>
              <h3 class="folio-h3">${isEdit ? "编辑邮箱配置" : "添加邮箱配置"}</h3>
              <p class="folio-p">选择服务商预设后填入邮箱与专用授权码，先测试连接即可自动读取所有文件夹与 Gmail 标签。</p>
            </div>
            ${ms.accounts.length > 0 ? `<button type="button" id="btn-mail-close-form" class="btn btn-ghost btn-sm">收起</button>` : ""}
          </div>

          <div class="field">
            <span>邮箱服务商预设</span>
            <div class="mail-preset-strip">${presetChipsHtml}</div>
          </div>

          ${outlookBannerHtml}

          <details id="mail-details-guide" class="mail-guide" ${guideIsOpen ? "open" : ""}>
            <summary>${esc(preset.guideTitle)}</summary>
            <ol class="mail-guide-steps">
              ${preset.steps.map((s) => `<li>${s}</li>`).join("")}
            </ol>
          </details>

          <form id="form-mail-config" class="form-stack">
            <div class="grid-2">
              <label class="field">
                <span>备注名</span>
                <input id="mail-f-label" type="text" value="${esc(f.label)}" placeholder="${esc(preset.labelPlaceholder || "如：主 Gmail 账单")}" ${ms.saving || isOAuthOnly ? "disabled" : ""}>
              </label>
              <label class="field">
                <span>邮箱地址 *</span>
                <input id="mail-f-username" type="text" inputmode="email" value="${esc(f.username)}" placeholder="${esc(preset.userPlaceholder || "name@gmail.com")}" autocomplete="off" required ${ms.saving || isOAuthOnly ? "disabled" : ""}>
              </label>
            </div>

            <div class="grid-2">
              <label class="field">
                <span>默认归属账号（同步入库自动标记）</span>
                <input id="mail-f-default-acc" type="text" list="account-presets" value="${esc(f.default_account_label)}" placeholder="如 个人 / 公司工作 / 家庭共享" ${ms.saving || isOAuthOnly ? "disabled" : ""}>
              </label>
              <label class="check-row" style="align-self:end;padding-bottom:9px">
                <input id="mail-f-enabled" type="checkbox" ${f.enabled !== false ? "checked" : ""} ${ms.saving || isOAuthOnly ? "disabled" : ""}>
                <span>参与「全部预览 / 一键同步全部邮箱」</span>
              </label>
            </div>

            <label class="field">
              <span>应用专用密码 / 授权码</span>
              <div class="input-row">
                <input id="mail-f-secret" type="${ms.showFormSecret ? "text" : "password"}" value="${esc(f.secret)}" placeholder="${esc(secretPlaceholder)}" autocomplete="new-password" ${ms.saving || isOAuthOnly ? "disabled" : ""}>
                <button type="button" id="btn-mail-toggle-form-secret" class="btn btn-soft btn-sm" ${isOAuthOnly ? "disabled" : ""}>${ms.showFormSecret ? "隐藏" : "显示"}</button>
              </div>
            </label>

            <div class="stack-8">
              <label class="check-row">
                <input id="mail-f-save-secret" type="checkbox" ${f.save_secret ? "checked" : ""} ${ms.saving || isOAuthOnly ? "disabled" : ""}>
                <span>将授权码加密存入本机账本</span>
              </label>
              ${osDiskWarningHtml}
            </div>

            ${serverBlockHtml}

            <div class="field">
              <span>网络代理模式</span>
              <div class="seg-pill compact mail-proxy-seg" role="radiogroup" aria-label="网络代理模式">
                <button type="button" class="seg-btn ${f.proxyMode === "direct" ? "active" : ""}" data-mail-proxy-mode="direct" ${ms.saving || isOAuthOnly ? "disabled" : ""}>直连</button>
                <button type="button" class="seg-btn ${f.proxyMode === "env" ? "active" : ""}" data-mail-proxy-mode="env" ${ms.saving || isOAuthOnly ? "disabled" : ""}>跟随系统环境变量 (HTTPS_PROXY)</button>
                <button type="button" class="seg-btn ${f.proxyMode === "custom" ? "active" : ""}" data-mail-proxy-mode="custom" ${ms.saving || isOAuthOnly ? "disabled" : ""}>自定义本地代理</button>
              </div>
              ${f.proxyMode === "custom" ? `
                <input id="mail-f-proxy-custom" type="text" value="${esc(f.proxyCustomUrl)}" placeholder="http://127.0.0.1:7890 或 socks5://127.0.0.1:7890" autocomplete="off" style="margin-top:8px" ${ms.saving || isOAuthOnly ? "disabled" : ""}>
              ` : ""}
            </div>

            <label class="field">
              <span>默认文件夹 / Gmail 标签${formMbInfo.fetched ? `（已读取 ${formMbInfo.list.length} 个真实文件夹）` : "（测试连接后自动列出全部真实文件夹）"}</span>
              ${renderMailboxSelectHtml("mail-f-mailbox", f.mailbox, formMbInfo, f.customMailboxMode, ms.saving || isOAuthOnly)}
            </label>

            ${defaultFiltersHtml}
            ${testBannerHtml}
            ${dupBannerHtml}
            ${formErrorHtml}

            <div class="mail-form-actions">
              <button type="button" id="btn-mail-test" class="btn btn-soft btn-sm" ${ms.testing || ms.saving || isOAuthOnly ? "disabled" : ""}>
                ${ms.testing ? `<span class="dial-spin" aria-hidden="true"></span>测试连接中…` : "测试连接并读取文件夹"}
              </button>
              <div class="btn-row">
                ${ms.accounts.length > 0 ? `<button type="button" id="btn-mail-cancel-form" class="btn btn-ghost btn-sm" ${ms.saving ? "disabled" : ""}>取消</button>` : ""}
                <button type="submit" id="btn-mail-save" class="btn btn-ink btn-sm" ${ms.saving || ms.testing || isOAuthOnly ? "disabled" : ""}>
                  ${ms.saving ? "保存中…" : "保存配置"}
                </button>
              </div>
            </div>
          </form>
        </div>
      `;
    }

    // 3. Two-Mode Pull & Preview Checklist Panel (collapsed while Add/Edit config form is open!)
    let pullCardHtml = "";
    if (selectedAcc && !isFormOpen) {
      const accId = selectedAcc.account_id;
      const cfg = getAccountPullConfig(selectedAcc);
      const pullMbInfo = getCachedMailboxes(accId, selectedAcc.provider);
      const activeMb = getActivePullMailbox(selectedAcc);
      const tempSecretVal = ms.tempSecrets.get(accId) || "";
      const preview = ms.previewByAccount.get(accId) || null;
      const previewErr = ms.previewErrorByAccount.get(accId) || "";
      const syncErr = ms.syncErrorByAccount.get(accId) || "";
      const syncResult = ms.syncResultByAccount.get(accId) || null;
      const filterText = ms.filterTextByAccount.get(accId) || "";
      const hideSynced = Boolean(ms.hideSyncedByAccount.get(accId));
      const busy = globalBusy;

      const tempSecretBoxHtml = !selectedAcc.has_saved_secret
        ? `
          <div class="mail-temp-secret">
            <div class="mail-temp-secret-head">
              <span>本次临时授权码</span>
              <span class="mail-temp-secret-note">仅保留在本次页面内存中，刷新或锁定账本立即清空，不写入硬盘或 localStorage</span>
            </div>
            <div class="input-row">
              <input id="mail-temp-secret-input" type="${ms.showTempSecret ? "text" : "password"}" value="${esc(tempSecretVal)}" placeholder="输入该邮箱的应用专用密码 / 授权码" autocomplete="off" ${busy ? "disabled" : ""}>
              <button type="button" id="btn-mail-toggle-temp-secret" class="btn btn-soft btn-sm" ${busy ? "disabled" : ""}>${ms.showTempSecret ? "隐藏" : "显示"}</button>
            </div>
          </div>
        `
        : "";

      const smartQuickBoxes = pullMbInfo.list.filter((m) => m.name.toUpperCase() === "INBOX" || m.is_gmail_all || /^\[Gmail\]\/All Mail$/i.test(m.name));
      const labelQuickBoxes = pullMbInfo.list.filter((m) => m.selectable && /^(subvault|账单|发票|receipt|invoice|billing)/i.test(m.name));

      const dayChipsHtml = MAIL_DAY_OPTIONS.map((opt) => `
        <button type="button" class="tap-chip ${cfg.pullDays === opt.days ? "active" : ""}" data-mail-days="${opt.days}" ${busy ? "disabled" : ""}>${esc(opt.label)}</button>
      `).join("");

      const queryFieldHtml = cfg.pullMode === "smart"
        ? `
          <div class="field">
            <div class="mail-query-head">
              <span>账单搜索关键词（支持 OR 组合）</span>
              <button type="button" id="btn-mail-reset-query" class="mail-text-link" ${busy ? "disabled" : ""}>恢复默认关键词</button>
            </div>
            <input id="mail-pull-query" type="text" value="${esc(cfg.pullQuery)}" placeholder="${esc(DEFAULT_MAIL_SEARCH_QUERY)}" ${busy ? "disabled" : ""}>
          </div>
        `
        : "";

      let previewSectionHtml = "";
      if (preview && preview.accountId === accId) {
        const totalItems = preview.items.length;
        const newCount = preview.items.filter((i) => !i.already_synced).length;
        const syncedCount = totalItems - newCount;
        const truncatedNote = preview.total_matched > totalItems
          ? `<span class="micro-pill slate">共匹配 ${preview.total_matched} 封，展示最新 ${totalItems} 封</span>`
          : "";

        previewSectionHtml = `
          <div class="mail-preview-wrap">
            <div class="mail-preview-toolbar">
              <div class="mail-preview-stats">
                <strong>预览清单</strong>
                <span class="micro-pill blue">${esc(preview.mailbox)}</span>
                <span class="micro-pill green">新邮件 ${newCount}</span>
                <span class="micro-pill slate">已同步 ${syncedCount}</span>
                ${truncatedNote}
              </div>
              <div class="mail-preview-tools">
                <button type="button" id="btn-mail-sel-new" class="btn btn-soft btn-sm" ${busy ? "disabled" : ""}>全选新邮件</button>
                <button type="button" id="btn-mail-sel-none" class="btn btn-ghost btn-sm" ${busy ? "disabled" : ""}>取消全选</button>
                <div class="search-capsule">
                  <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true"><circle cx="11" cy="11" r="7"/><path d="m20 20-3.5-3.5"/></svg>
                  <input id="mail-filter-input" type="search" value="${esc(filterText)}" placeholder="二次筛选发件人、主题…" aria-label="在预览列表中筛选发件人或主题">
                </div>
                <label class="check-row compact">
                  <input id="mail-chk-hide-synced" type="checkbox" ${hideSynced ? "checked" : ""}>
                  <span>隐藏已同步</span>
                </label>
              </div>
            </div>

            <div id="mail-checklist-table-wrap">${renderMailChecklistTableHtml()}</div>

            ${syncErr ? `<div class="form-error">${esc(syncErr)}</div>` : ""}

            <div id="mail-sync-bar" class="mail-sync-bar">${renderMailSyncBarHtml()}</div>
          </div>
        `;
      }

      const inlineResultHtml = renderMailResultCardHtml(syncResult);

      pullCardHtml = `
        <div class="folio-card pad-24 stack-14">
          <div class="mail-pull-head">
            <div class="mail-pull-id">
              <h3 class="folio-h3">拉取与预览账单邮件</h3>
              <span class="micro-pill blue">${esc(selectedAcc.label || selectedAcc.username)}</span>
              <span class="folio-p sensitive">${esc(selectedAcc.username)}</span>
            </div>
            <div class="btn-row">
              <button type="button" id="btn-mail-save-pull-defaults" class="btn btn-ghost btn-sm" ${busy ? "disabled" : ""} title="将当前的文件夹、天数、关键词保存为该邮箱默认设置">保存为默认筛选</button>
              <button type="button" id="btn-mail-refresh-folders" class="btn btn-soft btn-sm" ${ms.refreshingFolders || busy ? "disabled" : ""}>
                ${ms.refreshingFolders ? "读取文件夹中…" : `${ICO.folder} 刷新文件夹`}
              </button>
            </div>
          </div>

          <div class="mail-mode-grid" role="radiogroup" aria-label="选择拉取模式">
            <label class="choice-tile ${cfg.pullMode === "label" ? "active" : ""}">
              <input type="radio" name="mail-pull-mode" value="label" ${cfg.pullMode === "label" ? "checked" : ""} ${busy ? "disabled" : ""}>
              <div class="choice-copy">
                <div class="choice-head">专属标签 / 文件夹 <span class="micro-pill blue">推荐</span></div>
                <div class="choice-note">选定 <code>SubVault</code> / <code>账单</code> 等专属文件夹，默认拉取选定日期内全部新邮件（不限关键词）。</div>
              </div>
            </label>
            <label class="choice-tile ${cfg.pullMode === "smart" ? "active" : ""}">
              <input type="radio" name="mail-pull-mode" value="smart" ${cfg.pullMode === "smart" ? "checked" : ""} ${busy ? "disabled" : ""}>
              <div class="choice-copy">
                <div class="choice-head">收件箱智能筛选</div>
                <div class="choice-note">在 <code>INBOX</code> 或全部邮件中按账单关键词和时间范围快速检索发票与收据。</div>
              </div>
            </label>
          </div>

          <div class="mail-pull-grid">
            <div class="field">
              <div class="mail-query-head">
                <span>${cfg.pullMode === "label" ? "目标标签 / 文件夹" : "检索文件夹"}</span>
                ${cfg.pullMode === "smart" && smartQuickBoxes.length > 1 ? `
                  <div class="chip-strip">
                    ${smartQuickBoxes.map((b) => `<button type="button" class="mail-text-link" data-mail-quick-mb="${esc(b.name)}" ${busy ? "disabled" : ""}>${esc(b.is_gmail_all ? "切到所有邮件" : "切到收件箱")}</button>`).join(" · ")}
                  </div>
                ` : ""}
                ${cfg.pullMode === "label" && labelQuickBoxes.length > 0 ? `
                  <div class="chip-strip">
                    ${labelQuickBoxes.slice(0, 3).map((b) => `<button type="button" class="mail-text-link" data-mail-quick-mb="${esc(b.name)}" ${busy ? "disabled" : ""}>选 ${esc(b.name)}</button>`).join(" · ")}
                  </div>
                ` : ""}
              </div>
              ${renderMailboxSelectHtml("mail-pull-mailbox", activeMb, pullMbInfo, cfg.pullCustomMailbox, busy)}
            </div>

            <div class="field">
              <span>时间范围</span>
              <div class="chip-strip">${dayChipsHtml}</div>
            </div>
          </div>

          ${queryFieldHtml}

          <label class="check-row">
            <input id="mail-pull-extract-pdf" type="checkbox" ${cfg.pullExtractPdf ? "checked" : ""} ${busy ? "disabled" : ""}>
            <span>自动提取邮件中的 PDF 发票附件（推荐，适合 OpenAI / Stripe / 电子发票）</span>
          </label>

          ${tempSecretBoxHtml}

          ${previewErr ? `<div class="form-error">${esc(previewErr)}</div>` : ""}

          <div class="mail-step-row">
            <span class="folio-p">第一步先只读预览邮件列表，确认勾选后再拉取原件入库。</span>
            <button type="button" id="btn-mail-preview" class="btn btn-ink btn-sm" ${busy ? "disabled" : ""}>
              ${ms.previewing ? `<span class="dial-spin" aria-hidden="true"></span>正在检索邮箱…` : "预览待同步邮件"}
            </button>
          </div>

          ${previewSectionHtml}
          ${inlineResultHtml}
        </div>
      `;
    }

    pane.innerHTML = `
      <div class="page-intro">
        <h2>邮箱同步</h2>
        <p>直连 Gmail、QQ、163、企业邮或任意支持 IMAP 的邮箱，只读预览并把账单邮件与 PDF 发票原件安全存入本机账本。</p>
      </div>
      <div class="mail-shell">
        ${trustBannerHtml}
        ${accountsSectionHtml}
        ${configCardHtml}
        ${pullCardHtml}
      </div>
    `;

    bindMailPaneEvents(pane);
  }

  function bindMailPaneEvents(pane) {
    const ms = mailState();
    const selectedAcc = getSelectedMailAccount();
    const accId = selectedAcc?.account_id || "";
    const cfg = selectedAcc ? getAccountPullConfig(selectedAcc) : null;

    // Guide copy helper (no external URLs)
    pane.querySelectorAll("[data-mail-copy]").forEach((btn) => {
      btn.addEventListener("click", async (e) => {
        e.preventDefault();
        e.stopPropagation();
        const txt = btn.getAttribute("data-mail-copy") || "";
        try {
          await navigator.clipboard.writeText(txt);
          showToast(`已复制：${txt}`, "ok");
        } catch (_) {
          showToast(`请手动在浏览器打开：${txt}`, "info");
        }
      });
    });

    // Preserve <details> open states across re-renders
    $("mail-details-guide")?.addEventListener("toggle", (e) => { ms.detailsOpen.guide = e.target.open; });
    $("mail-details-advanced")?.addEventListener("toggle", (e) => { ms.detailsOpen.advanced = e.target.open; });
    $("mail-details-defaults")?.addEventListener("toggle", (e) => { ms.detailsOpen.defaults = e.target.open; });

    // Multi-account batch controls
    $("btn-mail-preview-all")?.addEventListener("click", () => runMailBatch("preview"));
    $("btn-mail-sync-all")?.addEventListener("click", () => runMailBatch("sync"));
    $("btn-mail-batch-stop")?.addEventListener("click", () => { ms.batchCancelled = true; });

    // Saved account selection & toolbar actions
    pane.querySelectorAll("[data-mail-select-acc]").forEach((btn) => {
      btn.addEventListener("click", () => {
        if (ms.syncing || ms.previewing || ms.batchBusy) return;
        selectMailAccount(btn.getAttribute("data-mail-select-acc"));
        renderMailPane();
      });
    });
    $("btn-mail-add-account")?.addEventListener("click", () => openMailConfigForm(null));
    $("btn-mail-edit-account")?.addEventListener("click", () => {
      if (selectedAcc) openMailConfigForm(selectedAcc);
    });
    $("btn-mail-ask-delete")?.addEventListener("click", () => {
      if (!selectedAcc) return;
      ms.deleteConfirmId = selectedAcc.account_id;
      renderMailPane();
    });
    $("btn-mail-del-cancel")?.addEventListener("click", () => { ms.deleteConfirmId = null; renderMailPane(); });
    $("btn-mail-del-confirm")?.addEventListener("click", () => { if (ms.deleteConfirmId) deleteMailAccount(ms.deleteConfirmId); });

    // Config form bindings
    $("btn-mail-close-form")?.addEventListener("click", () => { ms.showConfigForm = false; ms.editingAccountId = null; ms.duplicateConfirm = false; renderMailPane(); });
    $("btn-mail-cancel-form")?.addEventListener("click", () => { ms.showConfigForm = false; ms.editingAccountId = null; ms.duplicateConfirm = false; renderMailPane(); });

    pane.querySelectorAll("[data-mail-preset]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const nextId = btn.getAttribute("data-mail-preset") || "custom";
        const preset = getPresetById(nextId);
        ms.form.provider = preset.id;
        ms.form.host = preset.host;
        ms.form.port = String(preset.port || 993);
        if (!ms.form.search_query) ms.form.search_query = preset.defaultQuery || DEFAULT_MAIL_SEARCH_QUERY;
        ms.testStatus = null;
        ms.formError = "";
        ms.duplicateConfirm = false;
        ms.detailsOpen.guide = Boolean(preset.guideDefaultOpen);
        renderMailPane();
      });
    });

    $("mail-f-label")?.addEventListener("input", (e) => { ms.form.label = e.target.value; });
    $("mail-f-default-acc")?.addEventListener("input", (e) => { ms.form.default_account_label = e.target.value; });
    $("mail-f-enabled")?.addEventListener("change", (e) => { ms.form.enabled = e.target.checked; });
    $("mail-f-username")?.addEventListener("input", (e) => { ms.form.username = e.target.value; ms.duplicateConfirm = false; });
    $("mail-f-secret")?.addEventListener("input", (e) => { ms.form.secret = e.target.value; });
    $("mail-f-query")?.addEventListener("input", (e) => { ms.form.search_query = e.target.value; });
    $("mail-f-extract-pdf")?.addEventListener("change", (e) => { ms.form.extract_pdf_attachments = e.target.checked; });
    pane.querySelectorAll("[data-mail-f-days]").forEach((btn) => {
      btn.addEventListener("click", () => {
        ms.form.default_days = Number(btn.getAttribute("data-mail-f-days")) || 0;
        renderMailPane();
      });
    });
    const syncAdvSummary = () => {
      const el = pane.querySelector("#mail-details-advanced .mail-advanced-val");
      if (el) el.textContent = `${ms.form.host || "未填"}:${ms.form.port || "993"}`;
    };
    $("mail-f-host")?.addEventListener("input", (e) => { ms.form.host = e.target.value; ms.duplicateConfirm = false; syncAdvSummary(); });
    $("mail-f-port")?.addEventListener("input", (e) => { ms.form.port = e.target.value; ms.duplicateConfirm = false; syncAdvSummary(); });
    $("mail-f-proxy-custom")?.addEventListener("input", (e) => { ms.form.proxyCustomUrl = e.target.value; });
    $("mail-f-save-secret")?.addEventListener("change", (e) => { ms.form.save_secret = e.target.checked; });

    $("btn-mail-toggle-form-secret")?.addEventListener("click", () => {
      ms.showFormSecret = !ms.showFormSecret;
      const inp = $("mail-f-secret");
      if (inp) inp.type = ms.showFormSecret ? "text" : "password";
      const btn = $("btn-mail-toggle-form-secret");
      if (btn) btn.textContent = ms.showFormSecret ? "隐藏" : "显示";
    });

    pane.querySelectorAll("[data-mail-proxy-mode]").forEach((btn) => {
      btn.addEventListener("click", () => {
        ms.form.proxyMode = btn.getAttribute("data-mail-proxy-mode") || "direct";
        renderMailPane();
        if (ms.form.proxyMode === "custom") $("mail-f-proxy-custom")?.focus();
      });
    });

    $("mail-f-mailbox")?.addEventListener("change", (e) => {
      ms.duplicateConfirm = false;
      if (e.target.value === "__custom__") {
        ms.form.customMailboxMode = true;
        renderMailPane();
        $("mail-f-mailbox-custom")?.focus();
      } else {
        const wasCustom = ms.form.customMailboxMode;
        ms.form.customMailboxMode = false;
        ms.form.mailbox = e.target.value;
        if (wasCustom) renderMailPane();
      }
    });
    $("mail-f-mailbox-custom")?.addEventListener("input", (e) => { ms.form.mailbox = e.target.value; ms.duplicateConfirm = false; });

    $("btn-mail-test")?.addEventListener("click", () => runMailTest({ fromForm: true }));
    $("btn-mail-force-dup")?.addEventListener("click", () => saveMailAccountForm(true));
    $("form-mail-config")?.addEventListener("submit", (e) => {
      e.preventDefault();
      saveMailAccountForm(false);
    });

    // Pull & Preview controls
    $("btn-mail-save-pull-defaults")?.addEventListener("click", () => persistCurrentPullDefaults(selectedAcc));
    $("btn-mail-refresh-folders")?.addEventListener("click", () => runMailTest({ fromForm: false }));

    if (cfg) {
      pane.querySelectorAll('input[name="mail-pull-mode"]').forEach((rad) => {
        rad.addEventListener("change", () => {
          cfg.pullMode = rad.value === "smart" ? "smart" : "label";
          cfg.pullCustomMailbox = false;
          renderMailPane();
        });
      });

      $("mail-pull-mailbox")?.addEventListener("change", (e) => {
        if (e.target.value === "__custom__") {
          cfg.pullCustomMailbox = true;
          renderMailPane();
          $("mail-pull-mailbox-custom")?.focus();
        } else {
          const wasCustom = cfg.pullCustomMailbox;
          cfg.pullCustomMailbox = false;
          setActivePullMailbox(e.target.value, selectedAcc);
          if (wasCustom) renderMailPane();
        }
      });
      $("mail-pull-mailbox-custom")?.addEventListener("input", (e) => {
        setActivePullMailbox(e.target.value, selectedAcc);
      });

      pane.querySelectorAll("[data-mail-quick-mb]").forEach((btn) => {
        btn.addEventListener("click", () => {
          cfg.pullCustomMailbox = false;
          setActivePullMailbox(btn.getAttribute("data-mail-quick-mb"), selectedAcc);
          renderMailPane();
        });
      });

      pane.querySelectorAll("[data-mail-days]").forEach((btn) => {
        btn.addEventListener("click", () => {
          cfg.pullDays = Number(btn.getAttribute("data-mail-days")) || 0;
          renderMailPane();
        });
      });

      $("mail-pull-query")?.addEventListener("input", (e) => { cfg.pullQuery = e.target.value; });
      $("btn-mail-reset-query")?.addEventListener("click", () => {
        cfg.pullQuery = (selectedAcc ? getPresetById(selectedAcc.provider).defaultQuery : "") || DEFAULT_MAIL_SEARCH_QUERY;
        const inp = $("mail-pull-query");
        if (inp) inp.value = cfg.pullQuery;
      });

      $("mail-pull-extract-pdf")?.addEventListener("change", (e) => {
        cfg.pullExtractPdf = e.target.checked;
        const syncBar = $("mail-sync-bar");
        if (syncBar && ms.previewByAccount.get(accId)) {
          syncBar.innerHTML = renderMailSyncBarHtml();
          $("btn-mail-sync")?.addEventListener("click", runMailSync);
        }
      });
    }

    $("mail-temp-secret-input")?.addEventListener("input", (e) => {
      if (selectedAcc) ms.tempSecrets.set(selectedAcc.account_id, e.target.value);
    });
    $("btn-mail-toggle-temp-secret")?.addEventListener("click", () => {
      ms.showTempSecret = !ms.showTempSecret;
      const inp = $("mail-temp-secret-input");
      if (inp) inp.type = ms.showTempSecret ? "text" : "password";
      const btn = $("btn-mail-toggle-temp-secret");
      if (btn) btn.textContent = ms.showTempSecret ? "隐藏" : "显示";
    });

    $("btn-mail-preview")?.addEventListener("click", runMailPreview);

    // Checklist toolbar actions (partial updates to preserve search focus)
    $("btn-mail-sel-new")?.addEventListener("click", () => {
      const selSet = getSelectedUidsFor(accId);
      const visible = getVisiblePreviewItems(accId);
      visible.forEach((it) => {
        if (!it.already_synced && !(Number(it.size_bytes) > MAIL_MAX_BYTES) && it.bill_class !== "non_bill_likely") {
          selSet.add(Number(it.uid));
        }
      });
      updateMailChecklistPartial(pane);
    });
    $("btn-mail-sel-none")?.addEventListener("click", () => {
      getSelectedUidsFor(accId).clear();
      updateMailChecklistPartial(pane);
    });
    $("mail-filter-input")?.addEventListener("input", (e) => {
      ms.filterTextByAccount.set(accId, e.target.value);
      updateMailChecklistPartial(pane);
    });
    $("mail-chk-hide-synced")?.addEventListener("change", (e) => {
      ms.hideSyncedByAccount.set(accId, e.target.checked);
      updateMailChecklistPartial(pane);
    });

    bindMailChecklistEvents(pane);

    // Sync result card CTA buttons
    $("btn-mail-go-assets")?.addEventListener("click", () => navigateTo("assets", "all"));
    $("btn-mail-go-triage")?.addEventListener("click", () => navigateTo("triage"));
    pane.querySelectorAll("[data-mail-open-sid]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const sid = btn.getAttribute("data-mail-open-sid");
        const found = (state.workspace?.items || []).find((it) => it.source_id === sid);
        if (found) openDrawer(found);
      });
    });
  }

