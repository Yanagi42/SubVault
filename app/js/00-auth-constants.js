
  const TOKEN_STORE_KEY = "subvault_session_token_v1";
  let SESSION_TOKEN = "";
  const hashMatch = window.location.hash.match(/token=([0-9a-fA-F]+)/);
  if (hashMatch) {
    SESSION_TOKEN = hashMatch[1];
    try { sessionStorage.setItem(TOKEN_STORE_KEY, SESSION_TOKEN); } catch (_) {}
    try { window.history.replaceState(null, "", window.location.pathname); } catch (_) {}
  } else {
    try { SESSION_TOKEN = sessionStorage.getItem(TOKEN_STORE_KEY) || ""; } catch (_) {}
  }

  const ICO = {
    copy: `<svg viewBox="0 0 24 24" width="12" height="12" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="13" height="13" x="9" y="9" rx="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/></svg>`,
    check: `<svg viewBox="0 0 24 24" width="12" height="12" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><polyline points="20 6 9 17 4 12"/></svg>`,
    trendUp: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"><polyline points="22 7 13.5 15.5 8.5 10.5 2 17"/><polyline points="16 7 22 7 22 13"/></svg>`,
    trendDown: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"><polyline points="22 17 13.5 8.5 8.5 13.5 2 7"/><polyline points="16 17 22 17 22 11"/></svg>`,
    shield: `<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10"/><path d="m9 12 2 2 4-4"/></svg>`,
    receipt: `<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M4 2v20l2-1 2 1 2-1 2 1 2-1 2 1 2-1 2 1V2l-2 1-2-1-2 1-2-1-2 1-2-1-2 1Z"/><path d="M8 8h8M8 12h6"/></svg>`,
    key: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><circle cx="7.5" cy="15.5" r="4.5"/><path d="m21 2-9.6 9.6"/><path d="m15.5 7.5 3 3L22 7l-3-3"/></svg>`,
    sparkle: `<svg viewBox="0 0 24 24" width="24" height="24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="m12 3-1.9 5.8a2 2 0 0 1-1.3 1.3L3 12l5.8 1.9a2 2 0 0 1 1.3 1.3L12 21l1.9-5.8a2 2 0 0 1 1.3-1.3L21 12l-5.8-1.9a2 2 0 0 1-1.3-1.3Z"/></svg>`,
    plus: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M12 5v14M5 12h14"/></svg>`,
    calendar: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"><rect width="18" height="18" x="3" y="4" rx="2"/><path d="M16 2v4M8 2v4M3 10h18"/></svg>`,
    chart: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"><path d="M3 3v18h18"/><path d="m19 9-5 5-4-4-3 3"/></svg>`,
    bolt: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M13 2 3 14h9l-1 8 10-12h-9l1-8z"/></svg>`,
    eye: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"><path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7-10-7-10-7Z"/><circle cx="12" cy="12" r="3"/></svg>`,
    download: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" x2="12" y1="15" y2="3"/></svg>`,
    lock: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"><rect width="18" height="11" x="3" y="11" rx="2"/><path d="M7 11V7a5 5 0 0 1 10 0v4"/></svg>`,
    sun: `<svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"><circle cx="12" cy="12" r="4"/><path d="M12 2v2m0 16v2M4.93 4.93l1.41 1.41m11.32 11.32 1.41 1.41M2 12h2m16 0h2M6.34 17.66l-1.41 1.41M19.07 4.93l-1.41 1.41"/></svg>`,
    paper: `<svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M4 19.5v-15A2.5 2.5 0 0 1 6.5 2H20v20H6.5a2.5 2.5 0 0 1 0-5H20"/><path d="M8 7h8M8 11h6"/></svg>`,
    moon: `<svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z"/></svg>`,
    laptop: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"><rect width="16" height="12" x="4" y="4" rx="2"/><path d="M2 20h20"/></svg>`,
    refresh: `<svg viewBox="0 0 24 24" width="11" height="11" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12a9 9 0 0 0-9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/><path d="M3 12a9 9 0 0 0 9 9 9.75 9.75 0 0 0 6.74-2.74L21 16"/><path d="M16 16h5v5"/></svg>`,
    arrowRight: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12h14"/><path d="m12 5 7 7-7 7"/></svg>`,
    trash: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"><path d="M3 6h18"/><path d="M8 6V4h8v2"/><path d="M19 6l-1 14H6L5 6"/></svg>`,
    eyeOpen: `<svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"><path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7-10-7-10-7Z"/><circle cx="12" cy="12" r="3"/></svg>`,
    eyeOff: `<svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M9.9 4.24A9.1 9.1 0 0 1 12 4c6.5 0 10 8 10 8a17.6 17.6 0 0 1-2.16 3.19"/><path d="M6.6 6.6C3.9 8.4 2 12 2 12s3.5 8 10 8a9.7 9.7 0 0 0 5.4-1.6"/><path d="M9.9 9.9a3 3 0 0 0 4.2 4.2"/><path d="m2 2 20 20"/></svg>`,
    party: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M5.8 11.3 2 22l10.7-3.79"/><path d="M4 3h.01M22 8h.01M15 2h.01M22 20h.01"/><path d="m22 2-2.24.75a2.9 2.9 0 0 0-1.96 3.12c.1.86-.57 1.63-1.45 1.63h-.38c-.86 0-1.6.6-1.76 1.44L14 10"/><path d="M11 13c1.93 1.93 2.83 4.17 2 5-.83.83-3.07-.07-5-2-1.93-1.93-2.83-4.17-2-5 .83-.83 3.07.07 5 2Z"/></svg>`,
    fx: `<svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m17 2 4 4-4 4"/><path d="M3 11v-1a4 4 0 0 1 4-4h14"/><path d="m7 22-4-4 4-4"/><path d="M21 13v1a4 4 0 0 1-4 4H3"/></svg>`,
    mail: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><rect width="20" height="16" x="2" y="4" rx="2"/><path d="m22 7-8.97 5.7a1.94 1.94 0 0 1-2.06 0L2 7"/></svg>`,
    folder: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"/></svg>`,
  };

  // 空账本插画：会慢慢转动转盘的小金库，上面飘着两张票据
  const VAULT_ART = `
    <svg class="vault-art" viewBox="0 0 112 96" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <g class="va-paper p1" style="--r:-9deg">
        <rect x="26" y="4" width="26" height="32" rx="3" style="fill: var(--surface)" stroke-width="1.6"/>
        <path d="M31 12h10M31 17h15M31 22h12" stroke-width="1.6" stroke-opacity="0.45"/>
      </g>
      <g class="va-paper p2" style="--r:8deg">
        <rect x="58" y="2" width="26" height="32" rx="3" style="fill: var(--surface)" stroke-width="1.6"/>
        <path d="M63 10h8" stroke-width="2.2" style="stroke: var(--blue)"/>
        <path d="M63 16h15M63 21h11" stroke-width="1.6" stroke-opacity="0.45"/>
      </g>
      <rect x="14" y="24" width="84" height="62" rx="12" style="fill: var(--surface)" stroke-width="2"/>
      <rect x="20" y="30" width="72" height="50" rx="8" stroke-width="1.2" stroke-opacity="0.35"/>
      <path d="M14 40h-3M14 70h-3" stroke-width="4"/>
      <path d="M26 86v5M86 86v5" stroke-width="4"/>
      <circle cx="56" cy="55" r="18" stroke-width="2"/>
      <circle cx="56" cy="55" r="13" stroke-width="1" stroke-opacity="0.4" stroke-dasharray="1.5 3"/>
      <g class="va-wheel">
        <path d="M56 45v20M47.3 50l17.4 10M47.3 60l17.4-10" stroke-width="2.4"/>
        <circle cx="56" cy="55" r="3.5" fill="currentColor" stroke="none"/>
      </g>
    </svg>`;

  const LOCK_ART = `
    <svg viewBox="0 0 24 24" width="30" height="30" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <path class="fl-shackle" d="M7 11V7a5 5 0 0 1 10 0v4"/>
      <rect width="18" height="11" x="3" y="11" rx="2.5"/>
      <circle cx="12" cy="16.5" r="1.4" fill="currentColor" stroke="none"/>
    </svg>`;

  const THEMES = [
    { id: "gallery", label: "浅色" },
    { id: "paper", label: "暖白" },
    { id: "night", label: "深色" },
  ];

  const LIGHT_CHART_PALETTE = [
    "#2563eb",
    "#0d9488",
    "#7c3aed",
    "#d97706",
    "#e11d48",
    "#0284c7",
    "#10b981",
    "#6366f1",
  ];
  const DARK_CHART_PALETTE = [
    "#60a5fa",
    "#34d399",
    "#a78bfa",
    "#fbbf24",
    "#fb7185",
    "#38bdf8",
    "#2dd4bf",
    "#818cf8",
  ];
  function getChartPalette() {
    return state.theme === "night" ? DARK_CHART_PALETTE : LIGHT_CHART_PALETTE;
  }

  const BRAND_PRESETS = {
    openai: { bg: "#10a37f", mark: "AI" },
    anthropic: { bg: "#b85d3b", mark: "CL" },
    macbook: { bg: "#18181b", mark: "MB" },
    apple: { bg: "#18181b", mark: "AP" },
    github: { bg: "#24292f", mark: "GH" },
    jetbrains: { bg: "#6d28d9", mark: "JB" },
    netflix: { bg: "#dc2626", mark: "NF" },
    spotify: { bg: "#15803d", mark: "SP" },
    notion: { bg: "#334155", mark: "NT" },
    figma: { bg: "#7c3aed", mark: "FG" },
    raycast: { bg: "#e11d48", mark: "RC" },
    wps: { bg: "#2563eb", mark: "WP" },
    金山: { bg: "#2563eb", mark: "金" },
    支付宝: { bg: "#0284c7", mark: "支" },
    微信: { bg: "#16a34a", mark: "微" },
    哔哩: { bg: "#db2777", mark: "B" },
    腾讯: { bg: "#0284c7", mark: "腾" },
    阿里: { bg: "#ea580c", mark: "阿" },
    京东: { bg: "#dc2626", mark: "京" },
    百度: { bg: "#2563eb", mark: "百" },
  };

  const CURRENCY_SYMBOLS = {
    CNY: "¥", USD: "$", EUR: "€", GBP: "£", JPY: "JP¥", HKD: "HK$",
    CAD: "CA$", AUD: "AU$", SGD: "S$", TWD: "NT$", KRW: "₩", CHF: "CHF ", TRY: "₺",
  };

  const CURRENCY_NAMES = {
    CNY: "人民币", USD: "美元", EUR: "欧元", GBP: "英镑", JPY: "日元", HKD: "港币",
    CAD: "加元", AUD: "澳元", SGD: "新元", TWD: "新台币", KRW: "韩元", CHF: "瑞士法郎", TRY: "土耳其里拉",
  };

  const FX_CURRENCIES = ["CNY", "USD", "EUR", "GBP", "JPY", "HKD", "CAD", "AUD", "SGD", "TWD", "KRW", "CHF", "TRY"];
  // 静态本地参考汇率（1 单位外币约合人民币 CNY；纯离线估算，绝不联网，可由用户自定义）
  const DEFAULT_FX_RATES_TO_CNY = {
    CNY: 1,
    USD: 7.25,
    EUR: 7.85,
    GBP: 9.20,
    JPY: 0.048,
    HKD: 0.93,
    CAD: 5.25,
    AUD: 4.70,
    SGD: 5.40,
    TWD: 0.225,
    KRW: 0.0052,
    CHF: 8.20,
    TRY: 0.131,
  };
  const FX_TARGET_STORE_KEY = "subvault_fx_target_v1";
  const FX_RATES_STORE_KEY = "subvault_fx_rates_v1";

  const IMAGE_PREVIEW_MIMES = new Set(["image/png", "image/jpeg", "image/webp", "image/bmp", "image/gif"]);
  const EMAIL_PREVIEW_MIMES = new Set(["message/rfc822", "multipart/related"]);
  const SUPPORTED_IMPORT_EXTS = new Set([
    "pdf", "html", "htm", "eml", "mhtml", "mht", "csv", "xlsx", "xml", "zip", "txt",
    "png", "jpg", "jpeg", "webp", "bmp", "gif", "heic", "heif", "ofd",
  ]);

  const EXTRACTION_REASON_LABELS = {
    encrypted_pdf: "该 PDF 设有打开密码，无法自动提取文字，请对照原件或解密后补录。",
    scanned_pdf_no_text: "该 PDF 未包含可提取文字层（常见于图片扫描件），请对照左侧原件手动填写。",
    pdf_no_text: "该 PDF 未包含可提取文字层（常见于图片扫描件），请对照左侧原件手动填写。",
    pdf_empty: "该 PDF 未包含可提取文字层（常见于图片扫描件），请对照左侧原件手动填写。",
    scanned_pdf: "该 PDF 为图片扫描件，离线模式不执行 OCR，请对照左侧原件手动填写。",
    unmapped_font_encoding: "该 PDF 使用了缺少字形映射表（ToUnicode）的内嵌字体，文字无法可靠解码，请对照原件填写。",
    pdf_garbled_font: "该 PDF 缺少内嵌字体字形映射（ToUnicode），文字无法可靠解码，请对照原件填写。",
    pdf_missing_tounicode: "该 PDF 缺少内嵌字体字形映射（ToUnicode），文字无法可靠解码，请对照原件填写。",
    no_extractable_text: "未能在文件中提取到可用正文文字，原件已完整存证，请对照原件手动补录。",
    no_matching_lines: "已提取文字但未匹配到明确的实付金额（为避免误记，系统不做猜测），请对照原件补录。",
    pdf_unsupported: "该 PDF 结构暂不支持静态文字提取，原件已完整存证，请对照原件填写。",
    pdf_parse_error: "该 PDF 结构暂不支持静态文字提取，原件已完整存证，请对照原件填写。",
    webmail_shell_iframe_only: "该网页仅保存了邮箱外壳（正文位于外部 iframe 中），建议在邮件客户端导出 .eml 或打印为 PDF 后再导入。",
    email_has_pdf_attachment: "该邮件正文未直接包含账单金额，但附带了 PDF 附件；建议单独保存并导入该 PDF 账单。",
    image_no_ocr: "当前环境未启用本地截图 OCR，请对照左侧原件快速补录。",
    image_ocr_no_text: "已执行本机离线 OCR，但图片中未识别到可解析的账单文字，请对照左侧原件补录。",
    ocr_unavailable: "当前系统未检测到可用的本机 OCR 识别引擎，请对照左侧原件补录。",
    ocr_no_language_pack: "未检测到 Windows OCR 语言包，请在系统语言设置中启用中文或英文 OCR 后重试。",
    image_manual: "本地离线模式不对截图执行 OCR，请对照左侧原件快速补录。",
    heic_unsupported_preview: "HEIC / HEIF 照片暂不支持浏览器直接预览，原件已存证，请下载查看后补录。",
    csv_header_not_found: "未在表格前 50 行中识别到标准流水表头，请下载原件检查分隔符或编码。",
    csv_amount_column_missing: "已识别表格表头，但未找到有效的金额或借贷列，请检查原件列结构。",
    csv_no_rows: "表格中未解析到有效交易记录。",
    encrypted_or_legacy_xls: "该表格为加密文件或旧版 .xls 二进制格式，请在 Excel / WPS 中另存为无密码 .xlsx 或 .csv 后导入。",
    xlsx_encrypted: "该 .xlsx 文件设有打开密码，请先解除密码后再导入。",
    invalid_xlsx: "该 .xlsx 文件结构不完整或已损坏，请检查原件或另存为 .csv 后重试。",
    html_no_match: "未在邮件或网页中匹配到明确的实付金额（为避免误记，系统不做猜测），请对照原件补录。",
    no_match: "未在文件中匹配到明确的实付金额（为避免误记，系统不做猜测），请对照原件补录。",
    conflicting_amounts: "检测到多个不同的候选金额，系统未擅自决定，请在下方一键采用或对照原件填写。",
    conflicting_candidates: "检测到多个候选结果，系统未擅自决定，请对照左侧原件确认。",
    conflicting_periods: "检测到多个不同的服务周期，请在下方一键采用或对照原件填写起止日期。",
    credit_note_total: "检测到退款单或贷项通知单，系统未计入实付支出。",
    unjudged_order_total: "检测到未确认支付的订单或待付账单，系统未计入实付支出。",
    unsupported_format: "该文件格式暂不支持自动提取，已作为原件安全存证。",
    binary_attachment: "该文件为二进制附件，已作为原件安全存证，可对照下载原件手动补录。",
    eml_no_body: "邮件正文结构未能静态解析，可点击「查看纯文本」或「下载原件」核对。",
    mime_parse_error: "邮件 MIME 结构暂不支持静态提取，可点击「查看纯文本」或「下载原件」核对。",
  };

  const CYCLE_LABELS = {
    monthly: "月付",
    yearly: "年付",
    quarterly: "季付",
    semi_annual: "半年付",
    biennial: "两年付",
    weekly: "周付",
    custom: "自定义",
    one_time: "一次性",
    unknown: "未标注",
  };

  const CADENCE_UNIT_LABELS = {
    day: "天",
    week: "周",
    month: "个月",
    year: "年",
  };

  const LIFECYCLE_META = {
    active: { label: "在订", pill: "green" },
    trial: { label: "试用中", pill: "blue" },
    paused: { label: "已暂停", pill: "slate" },
    cancel_at_period_end: { label: "已取消续费", pill: "amber" },
    cancelled: { label: "已停用", pill: "slate" },
    unconfirmed: { label: "待核实", pill: "amber" },
  };

  const PHASE_KIND_LABELS = {
    trial: "免费试用",
    promo: "低价促销",
    regular: "恢复原价",
    scheduled: "计划调价",
  };

  function formatCycleLabel(cycle, unit, count) {
    if (cycle === "custom" && unit && Number(count) >= 1) {
      const n = Math.round(Number(count));
      if (n === 1 && unit === "month") return "月付";
      if (n === 1 && unit === "year") return "年付";
      if (n === 1 && unit === "week") return "周付";
      return `每 ${n} ${CADENCE_UNIT_LABELS[unit] || unit}`;
    }
    return CYCLE_LABELS[cycle] || "未标注";
  }

  const ASSET_KIND_META = {
    subscription: { label: "订阅", pill: "green" },
    license: { label: "买断", pill: "blue" },
    hardware: { label: "硬件", pill: "iris" },
    reimbursable: { label: "报销", pill: "amber" },
    general: { label: "账单", pill: "slate" },
  };

  const REIMBURSE_META = {
    pending: { label: "待报销", next: "submitted", cls: "pending" },
    submitted: { label: "已提交", next: "reimbursed", cls: "submitted" },
    reimbursed: { label: "已到账", next: "pending", cls: "reimbursed" },
  };

  const UNGROUPED_ACCOUNT = "__ungrouped__";

  const VERIFY_REASON_LABELS = {
    length_mismatch: "文件长度与校验清单不符（可能已被修改）",
    hash_mismatch: "文件 SHA-256 校验码不匹配（内容已被篡改）",
    missing_file: "缺少校验清单中记录的文件",
    extra_file: "目录中存在未登记的多余文件",
    manifest_missing: "目录中缺少 manifest.json 清单文件",
    manifest_invalid: "manifest.json 格式损坏或无法解析",
    snapshot_id_mismatch: "records.json 快照指纹与清单不一致",
    facts_csv_mismatch: "facts.csv 内容与 records.json 不一致",
  };

