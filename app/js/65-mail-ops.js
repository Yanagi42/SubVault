  // --- View M: Local Direct Read-Only Mail Sync (Gmail / IMAP) ---
  const DEFAULT_MAIL_SEARCH_QUERY = "receipt OR invoice OR billing OR 账单 OR 发票 OR 收据 OR 续订";
  const MAIL_MAX_BYTES = 8 * 1024 * 1024;
  const MAIL_DAY_OPTIONS = [
    { days: 30, label: "近 30 天" },
    { days: 90, label: "近 90 天" },
    { days: 365, label: "近 365 天" },
    { days: 0, label: "不限" },
  ];

  const MAIL_PROVIDER_PRESETS = [
    {
      id: "gmail",
      label: "Gmail（推荐）",
      short: "Gmail",
      host: "imap.gmail.com",
      port: 993,
      defaultMailbox: "INBOX",
      defaultQuery: DEFAULT_MAIL_SEARCH_QUERY,
      labelPlaceholder: "如：主 Gmail 账单",
      userPlaceholder: "name@gmail.com",
      oauth_required: false,
      guideTitle: "Gmail 3 步配置引导",
      guideDefaultOpen: true,
      steps: [
        `在 Google 账号安全设置开启「两步验证」；`,
        `打开 Google「应用专用密码」（<code>myaccount.google.com/apppasswords</code><button type="button" class="mail-copy-mini" data-mail-copy="myaccount.google.com/apppasswords">复制地址</button>），创建一个名为 <code>SubVault</code> 的 16 位专用密码（直接粘贴即可，空格会自动去除）；`,
        `在 Gmail 设置 →「转发和 POP/IMAP」确认已启用 IMAP；国内网络如未开 TUN 模式，请在下方代理栏填入本地代理（如 <code>http://127.0.0.1:7890</code> 或 <code>socks5://127.0.0.1:7890</code>）。`,
      ],
    },
    {
      id: "qq",
      label: "QQ 邮箱",
      short: "QQ 邮箱",
      host: "imap.qq.com",
      port: 993,
      defaultMailbox: "INBOX",
      defaultQuery: DEFAULT_MAIL_SEARCH_QUERY,
      labelPlaceholder: "如：QQ 个人账单",
      userPlaceholder: "123456@qq.com",
      oauth_required: false,
      guideTitle: "QQ 邮箱配置引导（16 位授权码）",
      guideDefaultOpen: false,
      steps: [
        `登录网页版 QQ 邮箱 →「设置」→「账户」；`,
        `在「POP3/IMAP/SMTP/Exchange/CardDAV/CalDAV 服务」中开启 <code>IMAP/SMTP 服务</code>；`,
        `按提示验证并生成 16 位授权码，粘贴到下方授权码栏（不要填 QQ 登录密码）。`,
      ],
    },
    {
      id: "163",
      label: "163 邮箱",
      short: "163 邮箱",
      host: "imap.163.com",
      port: 993,
      defaultMailbox: "INBOX",
      defaultQuery: DEFAULT_MAIL_SEARCH_QUERY,
      labelPlaceholder: "如：163 发票邮箱",
      userPlaceholder: "name@163.com",
      oauth_required: false,
      guideTitle: "163 邮箱配置引导（客户端授权密码）",
      guideDefaultOpen: false,
      steps: [
        `登录网页版网易 163 邮箱 →「设置」→「POP3/SMTP/IMAP」；`,
        `开启 <code>IMAP/SMTP 服务</code> 并新增客户端授权密码；`,
        `将授权密码粘贴到下方授权码栏（SubVault 已自动兼容网易 IMAP ID 握手协议）。`,
      ],
    },
    {
      id: "126",
      label: "126 邮箱",
      short: "126 邮箱",
      host: "imap.126.com",
      port: 993,
      defaultMailbox: "INBOX",
      defaultQuery: DEFAULT_MAIL_SEARCH_QUERY,
      labelPlaceholder: "如：126 账单邮箱",
      userPlaceholder: "name@126.com",
      oauth_required: false,
      guideTitle: "126 邮箱配置引导（客户端授权密码）",
      guideDefaultOpen: false,
      steps: [
        `登录网页版网易 126 邮箱 →「设置」→「POP3/SMTP/IMAP」；`,
        `开启 <code>IMAP/SMTP 服务</code> 并新增客户端授权密码；`,
        `粘贴授权密码到下方（已内置网易 IMAP ID 握手兼容）。`,
      ],
    },
    {
      id: "icloud",
      label: "iCloud",
      short: "iCloud",
      host: "imap.mail.me.com",
      port: 993,
      defaultMailbox: "INBOX",
      defaultQuery: DEFAULT_MAIL_SEARCH_QUERY,
      labelPlaceholder: "如：iCloud 账单",
      userPlaceholder: "name@icloud.com",
      oauth_required: false,
      guideTitle: "iCloud 邮箱配置引导（App 专用密码）",
      guideDefaultOpen: false,
      steps: [
        `确认 Apple 账户已开启双重认证；`,
        `在 Apple 账户安全设置（<code>account.apple.com</code>）→「登录与安全」→「App 专用密码」中新建一个名为 <code>SubVault</code> 的专用密码；`,
        `邮箱地址填完整 iCloud 邮箱，下方粘贴生成的专用密码。`,
      ],
    },
    {
      id: "tencent_exmail",
      label: "腾讯企业邮",
      short: "腾讯企业邮",
      host: "imap.exmail.qq.com",
      port: 993,
      defaultMailbox: "INBOX",
      defaultQuery: DEFAULT_MAIL_SEARCH_QUERY,
      labelPlaceholder: "如：公司腾讯企业邮",
      userPlaceholder: "name@company.com",
      oauth_required: false,
      guideTitle: "腾讯企业邮配置引导（客户端专用密码）",
      guideDefaultOpen: false,
      steps: [
        `登录腾讯企业邮网页版 →「设置」→「微信绑定 / 账户安全」；`,
        `开启 <code>安全登录</code> 后生成「客户端专用密码」；`,
        `填写完整企业邮箱地址与客户端专用密码，建议下方「默认归属账号」设为「公司工作」。`,
      ],
    },
    {
      id: "ali_exmail",
      label: "阿里企业邮",
      short: "阿里企业邮",
      host: "imap.qiye.aliyun.com",
      port: 993,
      defaultMailbox: "INBOX",
      defaultQuery: DEFAULT_MAIL_SEARCH_QUERY,
      labelPlaceholder: "如：公司阿里企业邮",
      userPlaceholder: "name@company.com",
      oauth_required: false,
      guideTitle: "阿里企业邮配置引导（第三方客户端安全密码）",
      guideDefaultOpen: false,
      steps: [
        `登录阿里企业邮箱网页版 →「设置」→「账户与安全」→「账户安全」；`,
        `开启「第三方客户端安全密码」并生成专用密码；`,
        `填写完整企业邮箱地址与专用密码，默认归属账号可设为「公司工作」。`,
      ],
    },
    {
      id: "fastmail",
      label: "Fastmail",
      short: "Fastmail",
      host: "imap.fastmail.com",
      port: 993,
      defaultMailbox: "INBOX",
      defaultQuery: DEFAULT_MAIL_SEARCH_QUERY,
      labelPlaceholder: "如：Fastmail 个人账单",
      userPlaceholder: "name@fastmail.com",
      oauth_required: false,
      guideTitle: "Fastmail 配置引导（App Password）",
      guideDefaultOpen: false,
      steps: [
        `打开 Fastmail Settings →「Privacy & Security」→「Integrations / App passwords」；`,
        `点击「New app password」，仅勾选 <code>IMAP (read-only)</code> 权限即可；`,
        `将生成的专用密码粘贴到下方授权码栏。`,
      ],
    },
    {
      id: "outlook",
      label: "Outlook / M365",
      short: "Outlook",
      host: "outlook.office365.com",
      port: 993,
      defaultMailbox: "INBOX",
      defaultQuery: DEFAULT_MAIL_SEARCH_QUERY,
      labelPlaceholder: "Outlook / Microsoft 365",
      userPlaceholder: "name@outlook.com",
      oauth_required: true,
      unsupported_notice: "Microsoft 已全面停用 Outlook.com / Hotmail / Microsoft 365 的基础 IMAP 密码登录，必须使用 OAuth2 授权。当前本地纯 IMAP 离线版本暂不直连 Outlook，建议将账单邮件自动转发至 Gmail / QQ / 163 专属账单标签，或直接拖入导出的 .eml / PDF 发票。",
      guideTitle: "为什么暂不支持直连 Outlook / Microsoft 365？",
      guideDefaultOpen: true,
      steps: [
        `Microsoft 已强制要求 Modern Auth (OAuth2)，即使开启两步验证并生成应用密码也无法通过基础 IMAP 登录；`,
        `替代方案 1（推荐）：在 Outlook 设置自动转发规则，将含「Invoice / Receipt / 发票 / 账单」的邮件转发到已绑定的 Gmail / QQ / 163 邮箱；`,
        `替代方案 2：在桌面邮件客户端选中账单邮件导出为 <code>.eml</code> 或打印为 PDF，直接拖入 SubVault 窗口即可完整存证。`,
      ],
    },
    {
      id: "custom",
      label: "自定义 IMAP",
      short: "IMAP",
      host: "",
      port: 993,
      defaultMailbox: "INBOX",
      defaultQuery: DEFAULT_MAIL_SEARCH_QUERY,
      labelPlaceholder: "如：企业 / 自建邮箱",
      userPlaceholder: "billing@company.com",
      oauth_required: false,
      guideTitle: "自定义 IMAP 说明",
      guideDefaultOpen: false,
      steps: [
        `仅支持 IMAP over TLS（默认端口 <code>993</code>），不支持明文非加密远程连接；`,
        `填写邮箱服务商提供的 IMAP 主机地址、端口、完整邮箱地址与专用授权码；`,
        `如服务器需要本地代理访问，可在下方切换代理模式。`,
      ],
    },
  ];

  function parseMailProxy(proxyUrl) {
    const raw = String(proxyUrl || "").trim();
    if (!raw) return { mode: "direct", customUrl: "" };
    if (raw.toLowerCase() === "env") return { mode: "env", customUrl: "" };
    return { mode: "custom", customUrl: raw };
  }

  function buildMailProxy(mode, customUrl) {
    if (mode === "env") return "env";
    if (mode === "custom") return String(customUrl || "").trim();
    return "";
  }

  function createDefaultMailForm(providerId = "gmail", protection = "passphrase") {
    const preset = MAIL_PROVIDER_PRESETS.find((p) => p.id === providerId) || MAIL_PROVIDER_PRESETS[0];
    return {
      provider: preset.id,
      label: "",
      default_account_label: "",
      enabled: true,
      username: "",
      secret: "",
      save_secret: protection !== "os-disk",
      host: preset.host,
      port: String(preset.port || 993),
      mailbox: preset.defaultMailbox || "INBOX",
      customMailboxMode: false,
      proxyMode: "direct",
      proxyCustomUrl: "",
      default_days: 90,
      search_query: preset.defaultQuery || DEFAULT_MAIL_SEARCH_QUERY,
      extract_pdf_attachments: true,
      has_saved_secret: false,
    };
  }

  function createInitialMailState() {
    return {
      loaded: false,
      loadingAccounts: false,
      accounts: [],
      backendPresets: [],
      protection: null,
      selectedAccountId: "",
      showConfigForm: false,
      editingAccountId: null,
      deleteConfirmId: null,
      duplicateConfirm: false,
      tempSecrets: new Map(),
      showFormSecret: false,
      showTempSecret: false,
      form: createDefaultMailForm("gmail", "passphrase"),
      testing: false,
      testStatus: null,
      saving: false,
      formError: "",
      mailboxesByAccount: new Map(),
      // Per-account preserved pull/preview/sync/error state (切换邮箱不丢失现场)
      pullConfigByAccount: new Map(),
      previewByAccount: new Map(),
      selectedUidsByAccount: new Map(),
      filterTextByAccount: new Map(),
      hideSyncedByAccount: new Map(),
      syncResultByAccount: new Map(),
      previewErrorByAccount: new Map(),
      syncErrorByAccount: new Map(),
      batchStatusByAccount: new Map(),
      detailsOpen: { guide: null, advanced: false, defaults: false },
      previewing: false,
      syncing: false,
      batchBusy: false,
      batchMode: "",
      batchCancelled: false,
      refreshingFolders: false,
    };
  }

  function mailState() {
    if (!state.mail) state.mail = createInitialMailState();
    return state.mail;
  }

  function getMailProtection() {
    const ms = mailState();
    if (ms.protection === "passphrase" || ms.protection === "os-disk") return ms.protection;
    return state.workspace?.vault?.encrypted ? "passphrase" : "os-disk";
  }

  function getMailPresets() {
    const ms = mailState();
    const backendList = Array.isArray(ms.backendPresets)
      ? ms.backendPresets
      : (ms.backendPresets && typeof ms.backendPresets === "object" ? Object.values(ms.backendPresets) : []);
    return MAIL_PROVIDER_PRESETS.map((base) => {
      const match = backendList.find((b) => b && (b.id === base.id || b.provider === base.id));
      if (!match) return base;
      return {
        ...base,
        host: match.host !== undefined ? String(match.host) : base.host,
        port: Number(match.port) || base.port,
        defaultMailbox: match.default_mailbox || match.mailbox || base.defaultMailbox,
        defaultQuery: match.default_search_query || match.default_query || match.search_query || base.defaultQuery,
        secretHint: match.secret_hint || base.secretHint || "",
        oauth_required: match.oauth_required !== undefined ? Boolean(match.oauth_required) : Boolean(base.oauth_required),
        unsupported_notice: match.unsupported_notice || base.unsupported_notice || "",
      };
    });
  }

  function getPresetById(id) {
    const list = getMailPresets();
    return list.find((p) => p.id === id) || list[0];
  }

  function formatMailSyncTime(ts) {
    const n = Number(ts);
    if (!Number.isFinite(n) || n <= 0) return "";
    const ms = n < 1e12 ? n * 1000 : n;
    return formatTime(ms);
  }

  function formatMailDate(item) {
    if (item?.date_iso) return item.date_iso;
    const raw = String(item?.internal_date || "").trim();
    if (!raw) return "—";
    const d = new Date(raw);
    if (!isNaN(d.getTime())) return isoOf(d);
    return raw.slice(0, 12);
  }

  function normalizeMailboxList(raw) {
    if (!Array.isArray(raw)) return [];
    const seen = new Set();
    const out = [];
    for (const m of raw) {
      if (!m) continue;
      const name = typeof m === "string" ? m : String(m.name || "").trim();
      if (!name || seen.has(name)) continue;
      seen.add(name);
      out.push({
        name,
        selectable: typeof m === "string" ? true : m.selectable !== false,
        is_gmail_all: typeof m === "string" ? false : Boolean(m.is_gmail_all),
      });
    }
    return out;
  }

  function formatMailboxOptionLabel(mb) {
    if (!mb) return "";
    if (mb.name.toUpperCase() === "INBOX") return `${mb.name}（收件箱）`;
    if (mb.is_gmail_all || /^\[Gmail\]\/All Mail$/i.test(mb.name)) return `${mb.name}（所有邮件）`;
    return mb.name;
  }

  function getCachedMailboxes(key, provider) {
    const ms = mailState();
    const cached = ms.mailboxesByAccount.get(key);
    if (cached && cached.length) return { fetched: true, list: cached };
    const fallback = [{ name: "INBOX", selectable: true, is_gmail_all: false }];
    if (provider === "gmail") {
      fallback.push({ name: "[Gmail]/All Mail", selectable: true, is_gmail_all: true });
    }
    return { fetched: false, list: fallback };
  }

  function getSelectedMailAccount() {
    const ms = mailState();
    return ms.accounts.find((a) => a.account_id === ms.selectedAccountId) || null;
  }

  function getAccountPullConfig(acc) {
    const ms = mailState();
    if (!acc) {
      return { pullMode: "label", pullLabelMailbox: "INBOX", pullSmartMailbox: "INBOX", pullCustomMailbox: false, pullDays: 90, pullQuery: DEFAULT_MAIL_SEARCH_QUERY, pullExtractPdf: true };
    }
    let cfg = ms.pullConfigByAccount.get(acc.account_id);
    if (!cfg) {
      const savedMb = String(acc.mailbox || "INBOX").trim() || "INBOX";
      const isInboxLike = savedMb.toUpperCase() === "INBOX" || /^\[Gmail\]\/All Mail$/i.test(savedMb);
      const cached = ms.mailboxesByAccount.get(acc.account_id) || [];
      const gmailAll = cached.find((m) => m.is_gmail_all || /^\[Gmail\]\/All Mail$/i.test(m.name));
      cfg = {
        pullMode: !isInboxLike ? "label" : (acc.search_query ? "smart" : "label"),
        pullLabelMailbox: savedMb,
        pullSmartMailbox: isInboxLike ? savedMb : (gmailAll ? gmailAll.name : "INBOX"),
        pullCustomMailbox: false,
        pullDays: acc.default_days === 0 ? 0 : (Number(acc.default_days) || 90),
        pullQuery: String(acc.search_query || "").trim() || getPresetById(acc.provider).defaultQuery || DEFAULT_MAIL_SEARCH_QUERY,
        pullExtractPdf: acc.extract_pdf_attachments !== false,
      };
      ms.pullConfigByAccount.set(acc.account_id, cfg);
    }
    return cfg;
  }

  function getActivePullMailbox(acc) {
    const cfg = getAccountPullConfig(acc || getSelectedMailAccount());
    return (cfg.pullMode === "smart" ? cfg.pullSmartMailbox : cfg.pullLabelMailbox) || "INBOX";
  }

  function setActivePullMailbox(val, acc) {
    const cfg = getAccountPullConfig(acc || getSelectedMailAccount());
    const clean = String(val || "").trim() || "INBOX";
    if (cfg.pullMode === "smart") cfg.pullSmartMailbox = clean;
    else cfg.pullLabelMailbox = clean;
  }

  function getSelectedUidsFor(accountId) {
    const ms = mailState();
    if (!ms.selectedUidsByAccount.has(accountId)) ms.selectedUidsByAccount.set(accountId, new Set());
    return ms.selectedUidsByAccount.get(accountId);
  }

  function selectMailAccount(accountId, opts = {}) {
    const ms = mailState();
    ms.selectedAccountId = accountId || "";
    ms.deleteConfirmId = null;
    ms.showTempSecret = false;
    const acc = getSelectedMailAccount();
    if (acc && opts.resetPull) {
      ms.pullConfigByAccount.delete(acc.account_id);
      getAccountPullConfig(acc);
    }
  }

  function openMailConfigForm(accountToEdit) {
    const ms = mailState();
    const prot = getMailProtection();
    ms.showConfigForm = true;
    ms.formError = "";
    ms.testStatus = null;
    ms.duplicateConfirm = false;
    ms.showFormSecret = false;
    ms.deleteConfirmId = null;
    ms.detailsOpen = { guide: null, advanced: false, defaults: false };
    if (accountToEdit) {
      const proxy = parseMailProxy(accountToEdit.proxy_url);
      ms.editingAccountId = accountToEdit.account_id;
      ms.form = {
        provider: accountToEdit.provider || "custom",
        label: accountToEdit.label || "",
        default_account_label: accountToEdit.default_account_label || "",
        enabled: accountToEdit.enabled !== false,
        username: accountToEdit.username || "",
        secret: "",
        save_secret: accountToEdit.save_secret !== false,
        host: accountToEdit.host || getPresetById(accountToEdit.provider).host || "",
        port: String(accountToEdit.port || 993),
        mailbox: accountToEdit.mailbox || "INBOX",
        customMailboxMode: false,
        proxyMode: proxy.mode,
        proxyCustomUrl: proxy.customUrl,
        default_days: accountToEdit.default_days === 0 ? 0 : (Number(accountToEdit.default_days) || 90),
        search_query: accountToEdit.search_query ?? (getPresetById(accountToEdit.provider).defaultQuery || DEFAULT_MAIL_SEARCH_QUERY),
        extract_pdf_attachments: accountToEdit.extract_pdf_attachments !== false,
        has_saved_secret: Boolean(accountToEdit.has_saved_secret),
      };
    } else {
      ms.editingAccountId = null;
      ms.form = createDefaultMailForm("gmail", prot);
    }
    renderMailPane();
    requestAnimationFrame(() => {
      const u = $("mail-f-username");
      if (u && !u.disabled) { u.focus(); u.scrollIntoView({ behavior: motionOK() ? "smooth" : "auto", block: "center" }); }
    });
  }

  async function loadMailAccounts(opts = {}) {
    const ms = mailState();
    if (ms.loadingAccounts && !opts.force) return;
    ms.loadingAccounts = true;
    if (!opts.silent && state.activeNav === "mail") renderMailPane();
    try {
      const res = await api("GET", "/api/mail/accounts");
      ms.accounts = Array.isArray(res.accounts) ? res.accounts : [];
      if (res.presets) ms.backendPresets = res.presets;
      if (res.protection === "passphrase" || res.protection === "os-disk") ms.protection = res.protection;
      ms.loaded = true;

      if (opts.selectAccountId && ms.accounts.some((a) => a.account_id === opts.selectAccountId)) {
        selectMailAccount(opts.selectAccountId, { resetPull: Boolean(opts.resetPull) });
      } else if (!ms.accounts.some((a) => a.account_id === ms.selectedAccountId)) {
        if (ms.accounts.length > 0) selectMailAccount(ms.accounts[0].account_id, { resetPull: true });
        else ms.selectedAccountId = "";
      }

      if (ms.accounts.length === 0 && !opts.silent) {
        ms.showConfigForm = true;
        ms.editingAccountId = null;
        if (!ms.form || !ms.form.username) {
          ms.form = createDefaultMailForm("gmail", getMailProtection());
        }
      }
    } catch (err) {
      if (err.status === 404) {
        state.mailSyncSupported = false;
        $("dock-nav-mail")?.classList.add("hidden");
      }
      if (!opts.silent) showToast(err.message || "读取邮箱配置失败", "error");
    } finally {
      ms.loadingAccounts = false;
      if (state.activeNav === "mail") renderMailPane();
    }
  }

  function openMailPane() {
    const ms = mailState();
    if (!ms.loaded) {
      loadMailAccounts();
    } else {
      renderMailPane();
    }
  }

  async function runMailTest(opts = {}) {
    const ms = mailState();
    const fromForm = Boolean(opts.fromForm);
    let payload;
    let cacheKey;

    if (fromForm) {
      const f = ms.form;
      const preset = getPresetById(f.provider);
      if (preset.oauth_required) {
        ms.formError = preset.unsupported_notice || "该邮箱要求 OAuth2 授权，当前纯 IMAP 模式暂不支持直连。";
        renderMailPane();
        return;
      }
      const host = String(f.host || "").trim();
      const port = Number(f.port) || 993;
      const username = String(f.username || "").trim();
      const secret = String(f.secret || "");
      const proxyUrl = buildMailProxy(f.proxyMode, f.proxyCustomUrl);
      ms.formError = "";
      ms.testStatus = null;

      if (!username) { ms.formError = "请先填写邮箱地址再测试连接"; renderMailPane(); return; }
      if (!host) { ms.formError = "请先填写 IMAP 服务器地址"; renderMailPane(); return; }
      if (f.proxyMode === "custom" && !proxyUrl) { ms.formError = "请填写本地代理地址（如 http://127.0.0.1:7890），或切回「直连」"; renderMailPane(); return; }

      if (secret.trim()) {
        payload = { provider: f.provider, host, port, username, secret, proxy_url: proxyUrl };
      } else if (ms.editingAccountId) {
        const memSecret = ms.tempSecrets.get(ms.editingAccountId) || "";
        if (!f.has_saved_secret && !memSecret) { ms.formError = "请填写应用专用密码 / 授权码后再测试连接"; renderMailPane(); return; }
        payload = { account_id: ms.editingAccountId, provider: f.provider, host, port, username, proxy_url: proxyUrl };
        if (memSecret) payload.temp_secret = memSecret;
      } else {
        ms.formError = "请先填写应用专用密码 / 授权码后再测试连接";
        renderMailPane();
        return;
      }
      cacheKey = ms.editingAccountId || "__draft__";
      ms.testing = true;
    } else {
      const acc = getSelectedMailAccount();
      if (!acc) return;
      const tempSecret = ms.tempSecrets.get(acc.account_id) || "";
      if (!acc.has_saved_secret && !tempSecret.trim()) {
        ms.previewErrorByAccount.set(acc.account_id, "该邮箱未保存授权码，请先在上方输入「本次临时授权码」");
        renderMailPane();
        $("mail-temp-secret-input")?.focus();
        return;
      }
      payload = { account_id: acc.account_id };
      if (tempSecret.trim()) payload.temp_secret = tempSecret;
      cacheKey = acc.account_id;
      ms.refreshingFolders = true;
      ms.previewErrorByAccount.delete(acc.account_id);
    }

    renderMailPane();
    try {
      const res = await api("POST", "/api/mail/test", payload);
      const boxes = normalizeMailboxList(res.mailboxes);
      if (boxes.length) {
        ms.mailboxesByAccount.set(cacheKey, boxes);
        if (fromForm && ms.editingAccountId) {
          ms.mailboxesByAccount.set(ms.editingAccountId, boxes);
        }
      }
      const selectableCount = boxes.filter((b) => b.selectable).length || boxes.length;
      const gmailTag = res.has_gmail_ext ? " · 支持 Gmail 关键词检索" : "";
      if (fromForm) {
        ms.testStatus = {
          ok: true,
          message: `连接成功（只读）· 读取到 ${selectableCount} 个文件夹${gmailTag}`,
          hasGmailExt: Boolean(res.has_gmail_ext),
          mailboxCount: selectableCount,
        };
        if (boxes.length && !boxes.some((b) => b.name === ms.form.mailbox)) {
          const inbox = boxes.find((b) => b.name.toUpperCase() === "INBOX") || boxes.find((b) => b.selectable) || boxes[0];
          if (inbox) ms.form.mailbox = inbox.name;
        }
      } else {
        showToast(`已读取 ${selectableCount} 个邮箱文件夹${gmailTag}`, "ok");
      }
    } catch (err) {
      const msg = err.message || "连接测试失败";
      if (fromForm) {
        ms.testStatus = { ok: false, message: msg };
      } else {
        const acc = getSelectedMailAccount();
        if (acc) ms.previewErrorByAccount.set(acc.account_id, msg);
        showToast(msg, "error");
      }
    } finally {
      ms.testing = false;
      ms.refreshingFolders = false;
      renderMailPane();
    }
  }

  async function saveMailAccountForm(allowDuplicate = false) {
    const ms = mailState();
    const f = ms.form;
    ms.formError = "";
    if (!allowDuplicate) ms.duplicateConfirm = false;

    const provider = f.provider || "custom";
    const preset = getPresetById(provider);
    if (preset.oauth_required) {
      ms.formError = preset.unsupported_notice || "该邮箱需要 OAuth2 授权，当前版本暂不支持保存直连配置。";
      renderMailPane();
      return;
    }
    const username = String(f.username || "").trim();
    const host = String(f.host || "").trim();
    const port = Number(f.port) || 993;
    const label = String(f.label || "").trim() || `${preset.short}（${username}）`;
    const proxyUrl = buildMailProxy(f.proxyMode, f.proxyCustomUrl);
    const mailbox = String(f.mailbox || "").trim() || "INBOX";

    if (!username) { ms.formError = "请填写邮箱地址"; renderMailPane(); return; }
    if (!host) { ms.formError = "请填写 IMAP 服务器地址"; renderMailPane(); return; }
    if (!Number.isInteger(port) || port < 1 || port > 65535) { ms.formError = "IMAP 端口需为 1–65535 之间的整数（通常为 993）"; renderMailPane(); return; }
    if (f.proxyMode === "custom" && !proxyUrl) { ms.formError = "请选择「直连」，或填入有效的本地代理地址（如 http://127.0.0.1:7890）"; renderMailPane(); return; }
    if (f.proxyMode === "custom" && !/^(https?|socks5h?):\/\//i.test(proxyUrl)) { ms.formError = "本地代理地址请包含协议前缀，例如 http://127.0.0.1:7890 或 socks5://127.0.0.1:7890"; renderMailPane(); return; }
    if (f.save_secret && !f.secret.trim() && !(ms.editingAccountId && f.has_saved_secret)) {
      ms.formError = "已勾选「将授权码加密存入本机账本」，请填写应用专用密码 / 授权码；或取消勾选改为每次同步时临时输入。";
      renderMailPane();
      return;
    }

    const payload = {
      provider,
      label,
      default_account_label: String(f.default_account_label || "").trim(),
      enabled: f.enabled !== false,
      host,
      port,
      username,
      save_secret: Boolean(f.save_secret),
      mailbox,
      proxy_url: proxyUrl,
      default_days: f.default_days === 0 ? 0 : (Number(f.default_days) || 90),
      search_query: String(f.search_query || "").trim(),
      extract_pdf_attachments: Boolean(f.extract_pdf_attachments),
      allow_duplicate: Boolean(allowDuplicate),
    };
    if (ms.editingAccountId) payload.account_id = ms.editingAccountId;
    if (f.save_secret && f.secret.trim()) payload.secret = f.secret;

    const typedSecretForSession = !f.save_secret && f.secret.trim() ? f.secret.trim() : "";

    ms.saving = true;
    renderMailPane();
    try {
      const res = await api("POST", "/api/mail/accounts/save", payload);
      const savedId = res.account?.account_id || res.account_id || ms.editingAccountId || "";
      if (savedId) {
        const draftBoxes = ms.mailboxesByAccount.get("__draft__");
        if (draftBoxes && draftBoxes.length && !ms.mailboxesByAccount.has(savedId)) {
          ms.mailboxesByAccount.set(savedId, draftBoxes);
        }
        ms.mailboxesByAccount.delete("__draft__");
        if (typedSecretForSession) {
          ms.tempSecrets.set(savedId, typedSecretForSession);
        } else if (f.save_secret) {
          ms.tempSecrets.delete(savedId);
        }
        ms.pullConfigByAccount.delete(savedId);
      }
      ms.showConfigForm = false;
      ms.editingAccountId = null;
      ms.duplicateConfirm = false;
      ms.testStatus = null;
      ms.form.secret = "";
      await loadMailAccounts({ force: true, selectAccountId: savedId, resetPull: true });
      showToast("邮箱配置已保存", "ok");
    } catch (err) {
      if (err.status === 409 || err.code === "duplicate_mail_account") {
        ms.duplicateConfirm = true;
        ms.formError = err.message || "该邮箱与文件夹配置已存在，请直接编辑现有配置，或点击下方「仍要重复添加」。";
      } else {
        ms.formError = err.message || "保存邮箱配置失败";
      }
    } finally {
      ms.saving = false;
      renderMailPane();
    }
  }

  async function persistCurrentPullDefaults(acc) {
    if (!acc) return;
    const cfg = getAccountPullConfig(acc);
    const activeMb = getActivePullMailbox(acc);
    try {
      await api("POST", "/api/mail/accounts/save", {
        account_id: acc.account_id,
        provider: acc.provider || "custom",
        label: acc.label || acc.username,
        default_account_label: acc.default_account_label || "",
        enabled: acc.enabled !== false,
        host: acc.host,
        port: acc.port || 993,
        username: acc.username,
        save_secret: acc.save_secret !== false,
        mailbox: activeMb,
        proxy_url: acc.proxy_url || "",
        default_days: cfg.pullDays,
        search_query: cfg.pullMode === "smart" ? String(cfg.pullQuery || "").trim() : "",
        extract_pdf_attachments: Boolean(cfg.pullExtractPdf),
        allow_duplicate: true,
      });
      await loadMailAccounts({ force: true, silent: true, selectAccountId: acc.account_id });
      showToast(`已将当前筛选条件保存为「${acc.label || acc.username}」默认设置`, "ok");
    } catch (err) {
      showToast(err.message || "保存默认筛选失败", "error");
    }
  }

  async function deleteMailAccount(accountId) {
    const ms = mailState();
    if (!accountId) return;
    try {
      await api("POST", "/api/mail/accounts/delete", { account_id: accountId });
      ms.tempSecrets.delete(accountId);
      ms.mailboxesByAccount.delete(accountId);
      ms.pullConfigByAccount.delete(accountId);
      ms.previewByAccount.delete(accountId);
      ms.selectedUidsByAccount.delete(accountId);
      ms.filterTextByAccount.delete(accountId);
      ms.hideSyncedByAccount.delete(accountId);
      ms.syncResultByAccount.delete(accountId);
      ms.previewErrorByAccount.delete(accountId);
      ms.syncErrorByAccount.delete(accountId);
      ms.batchStatusByAccount.delete(accountId);
      ms.deleteConfirmId = null;
      if (ms.editingAccountId === accountId) {
        ms.showConfigForm = false;
        ms.editingAccountId = null;
      }
      await loadMailAccounts({ force: true });
      showToast("已删除邮箱配置（已导入账单完整保留）", "ok");
    } catch (err) {
      showToast(err.message || "删除邮箱配置失败", "error");
    }
  }

  async function runMailPreviewFor(acc, opts = {}) {
    const ms = mailState();
    if (!acc) return { ok: false, skipped: "no_account" };
    const accId = acc.account_id;
    const cfg = getAccountPullConfig(acc);
    const mailbox = getActivePullMailbox(acc);
    const tempSecret = ms.tempSecrets.get(accId) || "";
    ms.previewErrorByAccount.delete(accId);
    ms.syncErrorByAccount.delete(accId);

    if (!acc.has_saved_secret && !tempSecret.trim()) {
      const msg = "该邮箱未保存授权码，需输入「本次临时授权码」";
      ms.previewErrorByAccount.set(accId, msg);
      if (!opts.batch) {
        renderMailPane();
        $("mail-temp-secret-input")?.focus();
      }
      return { ok: false, skipped: "missing_secret", message: msg };
    }

    const payload = {
      account_id: accId,
      mailbox,
      days: cfg.pullDays > 0 ? cfg.pullDays : 0,
      search_query: cfg.pullMode === "smart" ? String(cfg.pullQuery || "").trim() : "",
      max_items: 100,
    };
    if (tempSecret.trim()) payload.temp_secret = tempSecret;

    if (!opts.batch) {
      ms.previewing = true;
      renderMailPane();
    }
    try {
      const res = await api("POST", "/api/mail/preview", payload);
      const items = Array.isArray(res.items) ? res.items : [];
      ms.previewByAccount.set(accId, {
        accountId: accId,
        mailbox: res.mailbox || mailbox,
        uidvalidity: res.uidvalidity ?? 0,
        total_matched: Number(res.total_matched ?? items.length),
        items,
      });
      const selSet = new Set();
      let skippedNonBill = 0;
      for (const it of items) {
        if (!it.already_synced && !(Number(it.size_bytes) > MAIL_MAX_BYTES)) {
          if (it.bill_class === "non_bill_likely") {
            skippedNonBill += 1;
          } else {
            selSet.add(Number(it.uid));
          }
        }
      }
      ms.selectedUidsByAccount.set(accId, selSet);
      ms.filterTextByAccount.set(accId, "");
      ms.syncResultByAccount.delete(accId);
      const newCount = items.filter((i) => !i.already_synced && !(Number(i.size_bytes) > MAIL_MAX_BYTES)).length;
      if (!opts.batch) {
        const skipNote = skippedNonBill > 0 ? `（已自动跳过 ${skippedNonBill} 封疑似非账单邮件，可手动勾选）` : "";
        showToast(
          items.length === 0
            ? "未检索到符合条件的邮件"
            : newCount > 0
              ? `已预览 ${items.length} 封邮件，自动勾选 ${selSet.size} 封新账单${skipNote}`
              : `共匹配 ${items.length} 封邮件，均已同步过`,
          "ok",
        );
      }
      return { ok: true, total: items.length, newCount, selectedCount: selSet.size };
    } catch (err) {
      const msg = err.message || "预览待同步邮件失败";
      ms.previewErrorByAccount.set(accId, msg);
      if (!opts.batch) showToast(msg, "error");
      return { ok: false, message: msg };
    } finally {
      if (!opts.batch) {
        ms.previewing = false;
        renderMailPane();
      }
    }
  }

  async function runMailPreview() {
    const ms = mailState();
    const acc = getSelectedMailAccount();
    if (!acc || ms.previewing || ms.syncing || ms.batchBusy) return;
    await runMailPreviewFor(acc, { batch: false });
  }

  async function runMailSyncFor(acc, opts = {}) {
    const ms = mailState();
    if (!acc) return { ok: false };
    const accId = acc.account_id;
    const preview = ms.previewByAccount.get(accId);
    const cfg = getAccountPullConfig(acc);
    const selSet = getSelectedUidsFor(accId);
    // 严格剔除超过 8 MiB 的邮件
    const oversizedUids = new Set(
      (preview?.items || []).filter((it) => Number(it.size_bytes) > MAIL_MAX_BYTES).map((it) => Number(it.uid)),
    );
    const uids = [...selSet].filter((n) => Number.isInteger(n) && n > 0 && !oversizedUids.has(n));
    if (!uids.length) {
      if (!opts.batch) showToast("请先勾选要同步的邮件", "info");
      return { ok: true, synced_count: 0, pdf_attachment_count: 0, failed_count: 0 };
    }

    const tempSecret = ms.tempSecrets.get(accId) || "";
    if (!acc.has_saved_secret && !tempSecret.trim()) {
      const msg = "该邮箱未保存授权码，请先输入「本次临时授权码」";
      ms.syncErrorByAccount.set(accId, msg);
      if (!opts.batch) {
        renderMailPane();
        $("mail-temp-secret-input")?.focus();
      }
      return { ok: false, skipped: "missing_secret", message: msg };
    }

    const payload = {
      account_id: accId,
      mailbox: preview?.mailbox || getActivePullMailbox(acc),
      uids,
      extract_pdf_attachments: Boolean(cfg.pullExtractPdf),
      today: localTodayStr(),
    };
    if (tempSecret.trim()) payload.temp_secret = tempSecret;

    if (!opts.batch) {
      ms.syncing = true;
      ms.syncErrorByAccount.delete(accId);
      renderMailPane();
    }
    try {
      const res = await api("POST", "/api/mail/sync", payload);
      if (res.workspace && res.workspace.vault) {
        state.workspace = res.workspace;
        renderWorkspace();
      } else {
        await refreshWorkspace();
      }

      const failedUids = new Set();
      for (const e of Array.isArray(res.entries) ? res.entries : []) {
        if (e && (e.ok === false || e.status === "failed" || e.error) && e.uid) {
          failedUids.add(Number(e.uid));
        }
      }
      const syncedUidSet = new Set(uids.filter((u) => !failedUids.has(u)));
      if (preview && Array.isArray(preview.items)) {
        preview.items.forEach((it) => {
          if (syncedUidSet.has(Number(it.uid))) {
            it.already_synced = true;
            selSet.delete(Number(it.uid));
          }
        });
      }

      const resultObj = {
        mailbox: preview?.mailbox || getActivePullMailbox(acc),
        synced_count: Number(res.synced_count || 0),
        pdf_attachment_count: Number(res.pdf_attachment_count || 0),
        reused_count: Number(res.reused_count || 0),
        skipped_count: Number(res.skipped_count || 0),
        failed_count: Number(res.failed_count || 0),
        entries: Array.isArray(res.entries) ? res.entries : [],
      };
      ms.syncResultByAccount.set(accId, resultObj);

      if (!opts.batch) {
        const toastMsg = `同步完成：新入库 ${resultObj.synced_count} 封邮件`
          + (resultObj.pdf_attachment_count ? `，提取 ${resultObj.pdf_attachment_count} 份 PDF` : "")
          + (resultObj.failed_count ? `，失败 ${resultObj.failed_count}` : "");
        showToast(toastMsg, resultObj.failed_count && !resultObj.synced_count ? "error" : "ok");
        loadMailAccounts({ force: true, silent: true, selectAccountId: accId });
      }
      return { ok: true, ...resultObj };
    } catch (err) {
      const msg = err.message || "邮件同步失败";
      ms.syncErrorByAccount.set(accId, msg);
      if (!opts.batch) showToast(msg, "error");
      return { ok: false, message: msg };
    } finally {
      if (!opts.batch) {
        ms.syncing = false;
        renderMailPane();
        requestAnimationFrame(() => {
          $("mail-inline-result-anchor")?.scrollIntoView({ behavior: motionOK() ? "smooth" : "auto", block: "nearest" });
        });
      }
    }
  }

  async function runMailSync() {
    const ms = mailState();
    const acc = getSelectedMailAccount();
    if (!acc || !ms.previewByAccount.get(acc.account_id) || ms.syncing || ms.previewing || ms.batchBusy) return;
    await runMailSyncFor(acc, { batch: false });
  }

  // 3A 批量顺序多邮箱预览 / 一键全部同步
  async function runMailBatch(mode) {
    const ms = mailState();
    if (ms.batchBusy || ms.previewing || ms.syncing) return;
    const targets = ms.accounts.filter((a) => a.enabled !== false);
    if (!targets.length) {
      showToast("没有启用「参与一键同步」的邮箱", "info");
      return;
    }
    ms.batchBusy = true;
    ms.batchMode = mode;
    ms.batchCancelled = false;
    ms.batchStatusByAccount.clear();
    let totalNew = 0;
    let totalSynced = 0;
    let totalPdfs = 0;
    let skippedSecret = 0;
    let failedCount = 0;
    renderMailPane();

    try {
      for (const acc of targets) {
        if (ms.batchCancelled) break;
        const accId = acc.account_id;
        const tempSecret = ms.tempSecrets.get(accId) || "";
        if (!acc.has_saved_secret && !tempSecret.trim()) {
          skippedSecret += 1;
          ms.batchStatusByAccount.set(accId, { cls: "warn", text: "需临时授权码（已跳过）" });
          renderMailPane();
          continue;
        }
        ms.batchStatusByAccount.set(accId, { cls: "running", text: "检索中…" });
        renderMailPane();
        const prevRes = await runMailPreviewFor(acc, { batch: true });
        if (!prevRes.ok) {
          failedCount += 1;
          ms.batchStatusByAccount.set(accId, { cls: "err", text: "检索失败" });
          renderMailPane();
          continue;
        }
        totalNew += prevRes.newCount || 0;
        if (mode === "preview") {
          ms.batchStatusByAccount.set(accId, {
            cls: prevRes.newCount > 0 ? "done" : "warn",
            text: prevRes.newCount > 0 ? `新邮件 ${prevRes.newCount} 封` : "暂无新邮件",
          });
          renderMailPane();
          continue;
        }
        if (ms.batchCancelled) break;
        if (!prevRes.selectedCount) {
          ms.batchStatusByAccount.set(accId, { cls: "done", text: "已是最新" });
          renderMailPane();
          continue;
        }
        ms.batchStatusByAccount.set(accId, { cls: "running", text: `同步 ${prevRes.selectedCount} 封…` });
        renderMailPane();
        const syncRes = await runMailSyncFor(acc, { batch: true });
        if (!syncRes.ok) {
          failedCount += 1;
          ms.batchStatusByAccount.set(accId, { cls: "err", text: "同步失败" });
        } else {
          totalSynced += syncRes.synced_count || 0;
          totalPdfs += syncRes.pdf_attachment_count || 0;
          ms.batchStatusByAccount.set(accId, {
            cls: syncRes.failed_count > 0 ? "warn" : "done",
            text: `已入库 ${syncRes.synced_count}${syncRes.pdf_attachment_count ? ` + ${syncRes.pdf_attachment_count} PDF` : ""}`,
          });
        }
        renderMailPane();
      }
      if (mode === "sync") {
        await loadMailAccounts({ force: true, silent: true, selectAccountId: ms.selectedAccountId });
      }
      const parts = [];
      if (mode === "preview") parts.push(`全部预览完成：共发现 ${totalNew} 封新邮件`);
      else parts.push(`全部同步完成：新入库 ${totalSynced} 封${totalPdfs ? `、${totalPdfs} 份 PDF` : ""}`);
      if (skippedSecret) parts.push(`跳过 ${skippedSecret} 个需临时授权码的邮箱`);
      if (failedCount) parts.push(`失败 ${failedCount} 个`);
      showToast(parts.join("，"), failedCount && !totalSynced && !totalNew ? "error" : "ok");
    } finally {
      ms.batchBusy = false;
      ms.batchMode = "";
      renderMailPane();
    }
  }

