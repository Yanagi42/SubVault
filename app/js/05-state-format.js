  const state = {
    bootstrap: null,
    workspace: null,
    preferences: null,
    subscriptionsById: new Map(),
    subscriptionBySourceId: new Map(),
    theme: "gallery",
    privacyBlur: false,
    lobbyTab: "unlock",
    unlockMode: "passphrase",
    activeNav: "assets",
    collection: "all",
    viewMode: "cards",
    accountFilter: "",
    currencyFilter: "",
    categoryFilter: "",
    sortOrder: "recent",
    searchQuery: "",
    calendarYear: new Date().getFullYear(),
    calendarMonth: new Date().getMonth(),
    insightsScope: null,
    insightsExcludeReimbursed: false,
    insightsCurrency: "ALL",
    heroFxOpen: false,
    simCutIds: new Set(),
    triageSkippedIds: new Set(),
    triageBatchMode: false,
    triageSelectedIds: new Set(),
    triageBatchConfirm: false,
    triageLastCheckedIdx: -1,
    secondaryBatchMode: false,
    secondarySelectedIds: new Set(),
    secondaryBatchConfirm: false,
    secondaryLastCheckedIdx: -1,
    selectedSourceId: null,
    activeDrawerTab: "edit",
    drawerCancelOpen: false,
    pendingRecoveryKey: null,
    textViewActive: false,
    lastRedactedText: "",
    manualKind: "subscription",
    manualCycle: "monthly",
    manualAutoRenew: true,
    manualPromoEnabled: false,
    manualPromoKind: "promo",
    manualPromoDurMode: "cycles",
    editKind: "general",
    editPhases: [],
    editClearPeriod: false,
    cmdOpen: false,
    cmdIndex: 0,
    cmdActions: [],
    dragDepth: 0,
    csvUiState: new Map(),
    drawerReturnFocus: null,
    modalReturnFocus: null,
    cmdReturnFocus: null,
    fxTargetPref: "CNY",
    fxRatesToCny: { ...DEFAULT_FX_RATES_TO_CNY },
    fxReturnFocus: null,
    lightboxReturnFocus: null,
    lightboxSourceId: null,
    lightboxFilename: "",
    simScope: "auto",
    importBusy: false,
    importQueue: [],
    importAbortCtrl: null,
    importCancelled: false,
    importSummary: null,
    reextractSupported: true,
    mailSyncSupported: true,
    mail: null,
  };

  const $ = (id) => document.getElementById(id);

  function esc(str) {
    return String(str ?? "")
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;")
      .replace(/'/g, "&#39;");
  }

  function brandStyleFor(name) {
    const raw = (name || "账").trim();
    const low = raw.toLowerCase();
    for (const [key, preset] of Object.entries(BRAND_PRESETS)) {
      if (low.includes(key)) return preset;
    }
    let h = 0;
    for (let i = 0; i < raw.length; i++) h = (h * 31 + raw.charCodeAt(i)) >>> 0;
    const bg = LIGHT_CHART_PALETTE[h % LIGHT_CHART_PALETTE.length];
    const first = Array.from(raw)[0] || "S";
    const mark = /[\u4e00-\u9fff]/.test(first) ? first : raw.slice(0, 2).toUpperCase();
    return { bg, mark };
  }

  function formatWithCommas(s) {
    return String(s).replace(/\B(?=(\d{3})+(?!\d))/g, ",");
  }

  function renderEditorialMoney(currency, amountText, showCode = true) {
    if (!amountText) return "";
    const sym = CURRENCY_SYMBOLS[currency] || "";
    const [whole, frac] = String(amountText).split(".");
    const dec = frac !== undefined ? `<span class="money-dec">.${esc(frac)}</span>` : "";
    const code = showCode ? `<span class="money-code">${esc(currency)}</span>` : "";
    return `${esc(sym)}${esc(formatWithCommas(whole || "0"))}${dec}${code}`;
  }

  function formatMoney(currency, amountText) {
    if (!amountText) return "";
    const sym = CURRENCY_SYMBOLS[currency] || `${currency} `;
    const [whole, frac] = String(amountText).split(".");
    return `${sym}${formatWithCommas(whole || "0")}${frac !== undefined ? `.${frac}` : ""} ${currency}`;
  }

  function formatMoneyShort(currency, amountText) {
    if (!amountText) return "";
    const sym = CURRENCY_SYMBOLS[currency] || "";
    const [whole, frac] = String(amountText).split(".");
    return `${sym}${formatWithCommas(whole || "0")}${frac !== undefined ? `.${frac}` : ""}`;
  }

  function amountToCents(text) {
    if (text === null || text === undefined || text === "") return 0;
    const cleaned = String(text).trim().replace(/[,\s]/g, "");
    if (!cleaned) return 0;
    const neg = cleaned.startsWith("-");
    const unsigned = cleaned.replace(/^[+-]/, "");
    const parts = unsigned.split(".");
    const w = parseInt(parts[0], 10);
    if (!Number.isFinite(w)) return 0;
    const fracRaw = (parts[1] || "").replace(/\D/g, "");
    const f = parseInt(fracRaw.slice(0, 2).padEnd(2, "0"), 10) || 0;
    const total = w * 100 + f;
    return neg ? -total : total;
  }

  function centsToText(cents) {
    const abs = Math.abs(Math.round(cents));
    const sign = cents < 0 ? "-" : "";
    return `${sign}${Math.floor(abs / 100)}.${String(abs % 100).padStart(2, "0")}`;
  }

