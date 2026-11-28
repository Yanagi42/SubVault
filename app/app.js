(() => {
  "use strict";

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

  function canReextractItem(item) {
    if (!item || state.reextractSupported === false) return false;
    if (item.status_flags?.is_csv_statement) return false;
    if (extractCsvProvenance(item)) return false;
    const name = String(item.display_name || "");
    const baseMime = (item.media_type || "").split(";")[0].trim().toLowerCase();
    if (baseMime === "text/plain" && (name.startsWith("自录-") || /-row\d+\.txt$/i.test(name))) return false;
    if (item.extraction_meta?.origin === "manual" || item.is_manual) return false;
    if (baseMime.startsWith("image/")) {
      return Boolean(state.bootstrap?.features?.ocr_available)
        && ["image/png", "image/jpeg", "image/webp", "image/bmp", "image/gif", "image/tiff"].includes(baseMime);
    }
    return true;
  }

  // 优雅清理粘贴金额里的币种符号与千分位分隔符（如 ¥68.00 / US$19.99 / €12,50 / 1,299.00）
  function sanitizeAmountInput(raw) {
    let s = String(raw ?? "").trim();
    if (!s) return "";
    s = s.replace(/[\u00a0\s]+/g, "");
    s = s.replace(/^(?:≈|约)+/u, "");
    // 去掉前缀或后缀币种代码与符号
    s = s.replace(/^(?:US\$|HK\$|CA\$|AU\$|NT\$|JP¥|CN¥|S\$|RMB|CNY|USD|EUR|GBP|JPY|HKD|CAD|AUD|SGD|TWD|KRW|CHF|TRY|TL|[¥￥$€£₩₺])+/i, "");
    s = s.replace(/(?:土耳其里拉|里拉|RMB|CNY|USD|EUR|GBP|JPY|HKD|CAD|AUD|SGD|TWD|KRW|CHF|TRY|TL|[¥￥$€£₩₺元圆块])+$/i, "");
    // 全角逗号转半角
    s = s.replace(/，/g, ",");
    // 无歧义欧式小数逗号（如 19,99 或 1234,50）转小数点，其余逗号视为千分位移除
    if (/^[+-]?\d+,\d{1,2}$/.test(s)) {
      s = s.replace(",", ".");
    } else {
      s = s.replace(/,/g, "");
    }
    return s.trim();
  }

  function describeExtractionReason(item) {
    const code = item?.extraction_reason || item?.extraction_meta?.reason || "";
    if (!code) return "";
    if (EXTRACTION_REASON_LABELS[code]) return EXTRACTION_REASON_LABELS[code];
    // 若后端直接返回可读中文说明，原样展示
    if (/[\u4e00-\u9fff]/.test(code)) return code;
    return `提取说明：${code}`;
  }

  function getConflictFlags(item) {
    const flags = item?.status_flags || {};
    const cands = item?.candidates || [];
    const hasAmountConflict = Boolean(
      flags.has_amount_conflict !== undefined
        ? flags.has_amount_conflict
        : (flags.has_conflict && !item?.amount_fact && cands.some((c) => {
            const r = c?.value?.reason;
            return r === "conflicting_amounts" || r === "conflicting_candidates";
          }))
    );
    const hasPeriodConflict = Boolean(
      flags.has_period_conflict !== undefined
        ? flags.has_period_conflict
        : (flags.has_conflict && !item?.period_fact && cands.some((c) => c?.value?.reason === "conflicting_periods"))
    );
    return {
      hasAmountConflict,
      hasPeriodConflict,
      hasAnyConflict: Boolean(flags.has_conflict || hasAmountConflict || hasPeriodConflict),
    };
  }

  function isActiveCreditWarning(item) {
    return Boolean(item?.status_flags?.is_credit_or_order_warning && !item?.amount_fact?.value?.amount_text);
  }

  function getAmountCandidates(item) {
    const out = [];
    const seen = new Set();
    for (const c of item?.candidates || []) {
      const v = c?.value;
      if (!v || !v.amount_text) continue;
      if (c.kind === "csv_transaction" || c.kind === "credit_note_total" || c.kind === "unjudged_order_total") continue;
      const cur = String(v.currency || "").trim().toUpperCase();
      const amt = String(v.amount_text || "").trim();
      if (!amt) continue;
      const key = `${cur}|${amt}`;
      if (seen.has(key)) continue;
      seen.add(key);
      out.push({ currency: cur, amount_text: amt, excerpt: c.excerpt || "" });
    }
    return out;
  }

  function getPeriodCandidates(item) {
    const out = [];
    const seen = new Set();
    for (const c of item?.candidates || []) {
      const v = c?.value;
      if (!v || !v.period_start || !v.period_end) continue;
      const key = `${v.period_start}|${v.period_end}`;
      if (seen.has(key)) continue;
      seen.add(key);
      out.push({ period_start: String(v.period_start), period_end: String(v.period_end), excerpt: c.excerpt || "" });
    }
    return out;
  }

  function formatBytes(n) {
    if (!Number.isFinite(n)) return "";
    if (n < 1024) return `${n} B`;
    if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
    return `${(n / (1024 * 1024)).toFixed(2)} MB`;
  }

  function formatTime(ms) {
    if (!ms) return "";
    try { return new Date(ms).toLocaleString("zh-CN", { hour12: false }); } catch (_) { return String(ms); }
  }

  let toastTimer = null;
  function showToast(msg, kind = "info") {
    const el = $("toast");
    $("toast-msg").textContent = msg;
    el.className = `toast ${kind === "error" ? "toast-error" : kind === "ok" ? "toast-ok" : ""}`;
    el.classList.remove("hidden");
    void el.offsetWidth;
    el.classList.add("toast-anim");
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => el.classList.add("hidden"), 4200);
  }

  async function api(method, path, bodyObj, extraOpts) {
    const headers = { "X-SubVault-Token": SESSION_TOKEN };
    const opts = { method, headers };
    if (extraOpts && extraOpts.signal) opts.signal = extraOpts.signal;
    if (bodyObj !== undefined) {
      headers["Content-Type"] = "application/json";
      opts.body = JSON.stringify(bodyObj);
    }
    const resp = await fetch(path, opts);
    const data = await resp.json().catch(() => ({ ok: false, message: "响应解析失败" }));
    if (resp.status === 401 && data.error === "unauthorized") {
      try { sessionStorage.removeItem(TOKEN_STORE_KEY); } catch (_) {}
    }
    if (!resp.ok || data.ok === false) {
      const err = new Error(data.message || data.error || `请求失败 (${resp.status})`);
      err.code = data.error || "request_failed";
      err.status = resp.status;
      throw err;
    }
    return data;
  }

  const activeBlobUrls = new Set();
  const containerBlobUrls = new WeakMap();
  const previewLoadSeqs = new WeakMap();
  function trackBlobUrl(url, container) {
    if (container) {
      const prev = containerBlobUrls.get(container);
      if (prev) {
        try { URL.revokeObjectURL(prev); } catch (_) {}
        activeBlobUrls.delete(prev);
      }
      containerBlobUrls.set(container, url);
    }
    activeBlobUrls.add(url);
    return url;
  }
  function revokeBlobUrls() {
    for (const url of activeBlobUrls) {
      try { URL.revokeObjectURL(url); } catch (_) {}
    }
    activeBlobUrls.clear();
  }

  async function fetchAuthedBlob(path) {
    const resp = await fetch(path, { headers: { "X-SubVault-Token": SESSION_TOKEN } });
    if (!resp.ok) {
      const data = await resp.json().catch(() => ({}));
      if (resp.status === 401 && data.error === "unauthorized") {
        try { sessionStorage.removeItem(TOKEN_STORE_KEY); } catch (_) {}
      }
      throw new Error(data.message || data.error || `下载失败 (${resp.status})`);
    }
    const blob = await resp.blob();
    const disp = resp.headers.get("content-disposition") || "";
    let filename = "";
    const utf8Match = disp.match(/filename\*=UTF-8''([^;]+)/i);
    if (utf8Match) {
      try { filename = decodeURIComponent(utf8Match[1]); } catch (_) {}
    }
    if (!filename) {
      const asciiMatch = disp.match(/filename="([^"]+)"/i);
      if (asciiMatch) filename = asciiMatch[1];
    }
    return { blob, filename, contentType: resp.headers.get("content-type") || blob.type || "" };
  }

  async function downloadAuthedFile(path, fallbackName) {
    try {
      const { blob, filename } = await fetchAuthedBlob(path);
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = filename || fallbackName || "download.bin";
      document.body.appendChild(a);
      a.click();
      a.remove();
      setTimeout(() => URL.revokeObjectURL(url), 1500);
    } catch (err) {
      showToast(err.message || "下载失败", "error");
    }
  }

  async function loadAuthedPreviewInto(container, item) {
    if (!container || !item) return;
    const seq = (previewLoadSeqs.get(container) || 0) + 1;
    previewLoadSeqs.set(container, seq);
    const baseMime = (item.media_type || "").split(";")[0].trim().toLowerCase();
    const isPdf = baseMime === "application/pdf";
    const isImg = IMAGE_PREVIEW_MIMES.has(baseMime);
    const isHeic = baseMime === "image/heic" || baseMime === "image/heif" || /\.(heic|heif)$/i.test(item.display_name || "");
    const isHtml = baseMime === "text/html";
    const isEmail = EMAIL_PREVIEW_MIMES.has(baseMime);
    if (isHeic) {
      container.innerHTML = `<div class="preview-loading" style="padding:28px 20px;text-align:center;color:var(--ink-2);font-size:13px">浏览器暂不支持直接预览 HEIC / HEIF 照片。<br><span style="color:var(--ink-3);font-size:12px">原件已完整存证，可点击「下载原件」在系统相册查看，或转换为 JPG / PNG 后导入。</span></div>`;
      return;
    }
    if (!isPdf && !isImg && !isHtml && !isEmail) return;
    container.innerHTML = `<div class="preview-loading" style="padding:24px;text-align:center;color:var(--ink-3);font-size:13px">原件加载中…</div>`;
    try {
      const { blob, contentType } = await fetchAuthedBlob(`/api/sources/${encodeURIComponent(item.source_id)}/raw`);
      if (previewLoadSeqs.get(container) !== seq) return;
      const respMime = (contentType || "").split(";")[0].trim().toLowerCase();
      if (isHtml || (isEmail && respMime === "text/html")) {
        const buf = new Uint8Array(await blob.arrayBuffer());
        let htmlText;
        if (buf.length >= 2 && buf[0] === 0xFF && buf[1] === 0xFE) {
          htmlText = new TextDecoder("utf-16le").decode(buf);
        } else if (buf.length >= 2 && buf[0] === 0xFE && buf[1] === 0xFF) {
          htmlText = new TextDecoder("utf-16be").decode(buf);
        } else {
          try {
            htmlText = new TextDecoder("utf-8", { fatal: true }).decode(buf);
          } catch (_) {
            try { htmlText = new TextDecoder("gb18030").decode(buf); } catch (__) { htmlText = new TextDecoder("utf-8").decode(buf); }
          }
        }
        if (previewLoadSeqs.get(container) !== seq) return;
        const sanitizePreviewHtml = (rawHtml) => {
          const csp = "default-src 'none'; style-src 'unsafe-inline'; img-src data:; form-action 'none'; base-uri 'none'";
          try {
            const doc = new DOMParser().parseFromString(rawHtml, "text/html");
            doc.querySelectorAll('script, iframe, object, embed, base, meta[http-equiv="refresh" i], meta[http-equiv="content-security-policy" i]').forEach((el) => el.remove());
            doc.querySelectorAll("a[href], area[href]").forEach((el) => {
              const href = el.getAttribute("href");
              if (href !== null) el.setAttribute("data-href", href);
              el.removeAttribute("href");
            });
            doc.querySelectorAll("form[action]").forEach((el) => el.removeAttribute("action"));
            const head = doc.head || doc.documentElement?.insertBefore(doc.createElement("head"), doc.documentElement.firstChild);
            if (head) {
              const meta = doc.createElement("meta");
              meta.setAttribute("http-equiv", "Content-Security-Policy");
              meta.setAttribute("content", csp);
              head.insertBefore(meta, head.firstChild);
            }
            return doc.documentElement ? `<!doctype html>\n${doc.documentElement.outerHTML}` : "";
          } catch (_) {
            return `<!doctype html><html><head><meta http-equiv="Content-Security-Policy" content="${csp}"></head><body><pre>${esc(rawHtml)}</pre></body></html>`;
          }
        };
        const iframe = document.createElement("iframe");
        iframe.setAttribute("sandbox", "");
        iframe.title = isEmail ? "邮件 HTML 原件" : "静态 HTML 原件";
        iframe.srcdoc = sanitizePreviewHtml(htmlText);
        container.innerHTML = "";
        container.appendChild(iframe);
      } else if (isEmail) {
        const text = await blob.text();
        if (previewLoadSeqs.get(container) !== seq) return;
        const pre = document.createElement("pre");
        pre.className = "code-sheet";
        pre.style.margin = "0";
        pre.style.borderRadius = "0";
        pre.textContent = text || "（无纯文本内容）";
        container.innerHTML = "";
        container.appendChild(pre);
      } else if (isPdf) {
        const pdfBlob = blob.type === "application/pdf" ? blob : new Blob([blob], { type: "application/pdf" });
        const url = trackBlobUrl(URL.createObjectURL(pdfBlob), container);
        const iframe = document.createElement("iframe");
        iframe.src = `${url}#navpanes=0&view=FitH`;
        iframe.title = "PDF 原件";
        container.innerHTML = "";
        container.appendChild(iframe);
      } else if (isImg) {
        const url = trackBlobUrl(URL.createObjectURL(blob), container);
        const img = document.createElement("img");
        img.src = url;
        img.alt = item.display_name || "原件截图";
        img.className = "zoomable-img";
        img.title = "点击放大查看原图";
        img.tabIndex = 0;
        img.setAttribute("role", "button");
        img.setAttribute("aria-label", `放大查看 ${item.display_name || "原件截图"}`);
        const openZoom = () => openImageLightbox(url, item);
        img.addEventListener("click", openZoom);
        img.addEventListener("keydown", (e) => {
          if (e.key === "Enter" || e.key === " ") { e.preventDefault(); openZoom(); }
        });
        container.innerHTML = "";
        container.appendChild(img);
      }
    } catch (err) {
      if (previewLoadSeqs.get(container) !== seq) return;
      container.innerHTML = `<div class="preview-loading" style="padding:24px;text-align:center;color:var(--ink-3);font-size:13px">原件预览失败：${esc(err.message)}</div>`;
    }
  }

  // --- Image Click-to-Zoom Lightbox ---
  function openImageLightbox(imgUrl, item) {
    const modal = $("modal-lightbox");
    if (!modal || !imgUrl) return;
    state.lightboxReturnFocus = document.activeElement;
    state.lightboxSourceId = item?.source_id || null;
    state.lightboxFilename = item?.display_name || "原件预览";
    $("lightbox-title").textContent = state.lightboxFilename;
    const img = $("lightbox-img");
    img.src = imgUrl;
    img.alt = state.lightboxFilename;
    const stage = $("lightbox-stage");
    stage.classList.remove("is-zoomed");
    $("btn-lightbox-zoom").textContent = "原始尺寸";
    $("btn-lightbox-dl").classList.toggle("hidden", !state.lightboxSourceId);
    modal.classList.remove("hidden");
    requestAnimationFrame(() => $("btn-lightbox-close")?.focus());
  }

  function closeImageLightbox() {
    const modal = $("modal-lightbox");
    if (!modal || modal.classList.contains("hidden")) return;
    modal.classList.add("hidden");
    $("lightbox-img").src = "";
    state.lightboxSourceId = null;
    const ret = state.lightboxReturnFocus;
    state.lightboxReturnFocus = null;
    if (ret && ret.isConnected) try { ret.focus(); } catch (_) {}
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

  function arrayBufferToBase64(buffer) {
    const bytes = new Uint8Array(buffer);
    let binary = "";
    const chunk = 0x8000;
    for (let i = 0; i < bytes.length; i += chunk) {
      binary += String.fromCharCode.apply(null, bytes.subarray(i, i + chunk));
    }
    return btoa(binary);
  }

  function downloadTextFile(filename, content) {
    const blob = new Blob([content], { type: "text/plain;charset=utf-8" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = filename;
    document.body.appendChild(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  }

  // --- Theme & Privacy ---
  function themeIconFor(themeId) {
    if (themeId === "night") return ICO.moon;
    if (themeId === "paper") return ICO.paper;
    return ICO.sun;
  }

  function applyTheme(themeId) {
    const found = THEMES.find((t) => t.id === themeId) || THEMES[0];
    state.theme = found.id;
    document.documentElement.setAttribute("data-theme", found.id);
    if ($("lobby-theme-label")) $("lobby-theme-label").textContent = found.label;
    const lobbyBtnSvg = $("lobby-theme-btn")?.querySelector("svg");
    if (lobbyBtnSvg) lobbyBtnSvg.outerHTML = themeIconFor(found.id);
    const topBtn = $("btn-theme-cycle");
    if (topBtn) {
      topBtn.innerHTML = themeIconFor(found.id);
      topBtn.title = `当前：${found.label}外观（点击切换）`;
    }
    try { localStorage.setItem("subvault_ui_theme_v3", found.id); } catch (_) {}
  }

  // 外观切换：从被点击的按钮处以圆形扩散揭开新主题（浏览器支持 View Transitions 时）
  function cycleTheme(ev) {
    const idx = THEMES.findIndex((t) => t.id === state.theme);
    const next = THEMES[(idx + 1) % THEMES.length];
    const swap = () => {
      applyTheme(next.id);
      if (state.workspace) renderWorkspace();
    };
    const origin = (ev && ev.currentTarget && ev.currentTarget.getBoundingClientRect)
      ? ev.currentTarget
      : ($("screen-workspace").classList.contains("hidden") ? $("lobby-theme-btn") : $("btn-theme-cycle"));
    if (typeof document.startViewTransition === "function" && motionOK() && origin) {
      const r = origin.getBoundingClientRect();
      const x = r.left + r.width / 2;
      const y = r.top + r.height / 2;
      const endR = Math.hypot(Math.max(x, window.innerWidth - x), Math.max(y, window.innerHeight - y));
      const vt = document.startViewTransition(swap);
      vt.ready.then(() => {
        document.documentElement.animate(
          { clipPath: [`circle(0px at ${x}px ${y}px)`, `circle(${endR}px at ${x}px ${y}px)`] },
          { duration: 620, easing: "cubic-bezier(0.22, 1, 0.36, 1)", pseudoElement: "::view-transition-new(root)" },
        );
      }).catch(() => {});
    } else {
      swap();
    }
    showToast(`已切换为${next.label}外观`);
  }

  function togglePrivacy(forceVal) {
    const nextVal = forceVal !== undefined ? forceVal : !state.privacyBlur;
    if (nextVal !== state.privacyBlur && forceVal === undefined) runPrivacySweep();
    state.privacyBlur = nextVal;
    document.body.classList.toggle("privacy-blur", state.privacyBlur);
    const btn = $("btn-privacy-toggle");
    btn.classList.toggle("active", state.privacyBlur);
    btn.setAttribute("aria-pressed", String(state.privacyBlur));
    btn.innerHTML = state.privacyBlur ? ICO.eyeOff : ICO.eyeOpen;
    if (state.privacyBlur) showToast("已拉上磨砂玻璃：金额、账号和密钥已隐藏，鼠标放上去可临时查看");
    else if (forceVal === undefined) showToast("磨砂玻璃已收起，金额恢复显示");
  }

  // 一块磨砂玻璃从左往右扫过屏幕，金额按横向位置依次模糊 / 清晰，与玻璃同步
  function runPrivacySweep() {
    if (!motionOK()) return;
    const w = window.innerWidth;
    const vh = window.innerHeight;
    const touched = [];
    document.querySelectorAll(".sensitive").forEach((el) => {
      const r = el.getBoundingClientRect();
      if (!r.width || r.bottom < 0 || r.top > vh) return;
      el.style.transitionDelay = `${Math.round(Math.max(0, Math.min(1, r.left / w)) * 320)}ms`;
      touched.push(el);
    });
    const sweep = document.createElement("div");
    sweep.className = "privacy-sweep";
    document.body.appendChild(sweep);
    setTimeout(() => {
      sweep.remove();
      touched.forEach((el) => { el.style.transitionDelay = ""; });
    }, 820);
  }

  // --- Delight Layer: motion helpers, particles, vault door, living numbers ---
  const motionQuery = window.matchMedia ? window.matchMedia("(prefers-reduced-motion: reduce)") : null;
  function motionOK() { return !(motionQuery && motionQuery.matches); }
  const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

  function pulseClass(el, cls, ms) {
    if (!el) return;
    el.classList.remove(cls);
    void el.offsetWidth;
    el.classList.add(cls);
    setTimeout(() => el.classList.remove(cls), ms);
  }

  function coinSymbol(cur) {
    const s = String(CURRENCY_SYMBOLS[cur] || "¥").trim();
    const m = s.match(/[¥$€£₩₺]/);
    return m ? m[0] : s.slice(0, 1);
  }

  // 粒子系统：彩带、圆点、小票据与会翻转的金币，共用同一个 canvas 与动画循环
  const fx = { particles: [], running: false, dpr: 1 };

  function fxCanvas() {
    const canvas = $("confetti-canvas");
    if (!canvas) return null;
    const dpr = Math.min(2, window.devicePixelRatio || 1);
    const w = window.innerWidth;
    const h = window.innerHeight;
    if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
      canvas.width = Math.round(w * dpr);
      canvas.height = Math.round(h * dpr);
      canvas.style.width = `${w}px`;
      canvas.style.height = `${h}px`;
    }
    fx.dpr = dpr;
    return canvas;
  }

  function drawParticle(ctx, p) {
    ctx.save();
    ctx.globalAlpha = Math.min(1, p.life / 22);
    ctx.translate(p.x, p.y);
    if (p.shape === "coin") {
      const flip = Math.cos((p.rot * Math.PI) / 180);
      ctx.scale(Math.max(0.14, Math.abs(flip)), 1);
      const r = p.size;
      const g = ctx.createRadialGradient(-r * 0.35, -r * 0.4, r * 0.1, 0, 0, r);
      g.addColorStop(0, "#fff4b8");
      g.addColorStop(0.55, "#f4c542");
      g.addColorStop(1, "#c88a0e");
      ctx.fillStyle = g;
      ctx.beginPath();
      ctx.arc(0, 0, r, 0, Math.PI * 2);
      ctx.fill();
      ctx.strokeStyle = "rgba(140, 90, 6, 0.55)";
      ctx.lineWidth = 1;
      ctx.stroke();
      if (Math.abs(flip) > 0.4) {
        ctx.fillStyle = "rgba(118, 70, 0, 0.78)";
        ctx.font = `800 ${Math.round(r * 1.1)}px system-ui, sans-serif`;
        ctx.textAlign = "center";
        ctx.textBaseline = "middle";
        ctx.fillText(p.symbol || "¥", 0, r * 0.08);
      }
    } else if (p.shape === "receipt") {
      ctx.rotate((p.rot * Math.PI) / 180);
      const w = p.size * 1.6;
      const h = p.size * 2.2;
      ctx.fillStyle = "#ffffff";
      ctx.strokeStyle = "rgba(17, 19, 24, 0.16)";
      ctx.lineWidth = 1;
      ctx.fillRect(-w / 2, -h / 2, w, h);
      ctx.strokeRect(-w / 2, -h / 2, w, h);
      ctx.fillStyle = p.color;
      ctx.fillRect(-w / 2 + 2, -h / 2 + 2.5, w - 4, 2);
      ctx.fillStyle = "rgba(17, 19, 24, 0.24)";
      ctx.fillRect(-w / 2 + 2, -h / 2 + 6.5, w * 0.62, 1.2);
      ctx.fillRect(-w / 2 + 2, -h / 2 + 9.5, w * 0.44, 1.2);
    } else if (p.shape === "dot") {
      ctx.fillStyle = p.color;
      ctx.beginPath();
      ctx.arc(0, 0, p.size * 0.6, 0, Math.PI * 2);
      ctx.fill();
    } else {
      ctx.rotate((p.rot * Math.PI) / 180);
      ctx.scale(1, Math.cos(p.rot * 0.06));
      ctx.fillStyle = p.color;
      ctx.fillRect(-p.size, -p.size * 0.42, p.size * 2, p.size * 0.84);
    }
    ctx.restore();
  }

  function fxSpawn(list) {
    if (!motionOK() || !list.length) return;
    const canvas = fxCanvas();
    if (!canvas) return;
    fx.particles.push(...list);
    if (fx.running) return;
    fx.running = true;
    canvas.classList.remove("hidden");
    const ctx = canvas.getContext("2d");
    const tick = () => {
      ctx.setTransform(1, 0, 0, 1, 0, 0);
      ctx.clearRect(0, 0, canvas.width, canvas.height);
      ctx.setTransform(fx.dpr, 0, 0, fx.dpr, 0, 0);
      const h = window.innerHeight;
      fx.particles = fx.particles.filter((p) => {
        p.vx *= p.drag;
        p.vy = p.vy * p.drag + p.g;
        p.x += p.vx;
        p.y += p.vy;
        p.rot += p.vr;
        p.life -= 1;
        if (p.life <= 0 || p.y > h + 40) return false;
        drawParticle(ctx, p);
        return true;
      });
      if (fx.particles.length) requestAnimationFrame(tick);
      else {
        ctx.setTransform(1, 0, 0, 1, 0, 0);
        ctx.clearRect(0, 0, canvas.width, canvas.height);
        canvas.classList.add("hidden");
        fx.running = false;
      }
    };
    requestAnimationFrame(tick);
  }

  // 满屏庆祝：彩带 + 小票据 + 金币；coins:true 时变成金币雨
  function launchConfetti(opts = {}) {
    const w = window.innerWidth;
    const palette = getChartPalette();
    const symbol = opts.symbol || coinSymbol(recurringTotals(state.groups)[0]?.[0] || "CNY");
    const list = Array.from({ length: opts.count || 110 }, (_, i) => {
      const roll = Math.random();
      const shape = opts.coins ? "coin" : roll < 0.14 ? "coin" : roll < 0.26 ? "receipt" : roll < 0.42 ? "dot" : "ribbon";
      return {
        x: Math.random() * w,
        y: -20 - Math.random() * 180,
        vx: (Math.random() - 0.5) * 3,
        vy: 2 + Math.random() * 3.5,
        g: 0.05 + Math.random() * 0.05,
        drag: 0.996,
        rot: Math.random() * 360,
        vr: (Math.random() - 0.5) * 12,
        size: shape === "coin" ? 7 + Math.random() * 4 : 4 + Math.random() * 3.5,
        color: palette[i % palette.length],
        shape,
        symbol,
        life: 280,
      };
    });
    fxSpawn(list);
  }

  // 局部迸发：从某个点向上喷出一小把金币 / 彩点
  function burstAt(x, y, opts = {}) {
    const palette = getChartPalette();
    const list = Array.from({ length: opts.count || 16 }, (_, i) => {
      const a = -Math.PI / 2 + (Math.random() - 0.5) * (opts.spread || 2.3);
      const sp = 3.5 + Math.random() * 4.5;
      const shape = opts.shape || (i % 3 === 0 ? "coin" : i % 3 === 1 ? "dot" : "ribbon");
      return {
        x, y,
        vx: Math.cos(a) * sp,
        vy: Math.sin(a) * sp,
        g: 0.22,
        drag: 0.97,
        rot: Math.random() * 360,
        vr: (Math.random() - 0.5) * 18,
        size: shape === "coin" ? 6 + Math.random() * 3 : 3 + Math.random() * 2.5,
        color: palette[i % palette.length],
        shape,
        symbol: opts.symbol || "¥",
        life: 62 + Math.random() * 22,
      };
    });
    fxSpawn(list);
  }

  function burstFrom(el, opts) {
    if (!el || !el.getBoundingClientRect) return;
    const r = el.getBoundingClientRect();
    if (!r.width) return;
    burstAt(r.left + r.width / 2, r.top + r.height / 2, opts);
  }

  // 字符“解码”效果：随机字符逐位落定为最终文本（不泄露任何真实字符；重复触发自动取消上一帧）
  const scrambleFrames = new WeakMap();
  function scrambleText(el, finalText, dur = 650) {
    if (!el) return;
    const prevRaf = scrambleFrames.get(el);
    if (prevRaf) cancelAnimationFrame(prevRaf);
    if (!motionOK()) { el.textContent = finalText; return; }
    const pool = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    const chars = Array.from(finalText);
    const t0 = performance.now();
    const step = (now) => {
      if (!el.isConnected) return;
      const p = Math.min(1, (now - t0) / dur);
      const settled = Math.floor(p * chars.length);
      el.textContent = chars.map((c, i) => (i < settled || /[\s·\-•]/.test(c) ? c : pool[Math.floor(Math.random() * pool.length)])).join("");
      if (p < 1) scrambleFrames.set(el, requestAnimationFrame(step));
      else { el.textContent = finalText; scrambleFrames.delete(el); }
    };
    scrambleFrames.set(el, requestAnimationFrame(step));
  }

  // 数字滚动：同一个 key 只在数值变化时从旧值滚到新值，搜索时的重复渲染不会重播
  const countMemory = new Map();
  function runCountUps(root) {
    if (!root) return;
    root.querySelectorAll("[data-countup]").forEach((el) => {
      const key = el.getAttribute("data-countup");
      const to = Number(el.getAttribute("data-cents")) || 0;
      const from = countMemory.has(key) ? countMemory.get(key) : 0;
      countMemory.set(key, to);
      if (from === to || !motionOK()) return;
      const cur = el.getAttribute("data-cur") || "";
      const mode = el.getAttribute("data-count-mode") || "editorial";
      const withCode = el.getAttribute("data-code") === "1";
      const paint = (c) => (mode === "short"
        ? esc(formatMoneyShort(cur, centsToText(c)))
        : renderEditorialMoney(cur, centsToText(c), withCode));
      const finalHtml = el.innerHTML;
      const dur = Math.min(1150, 480 + Math.log10(Math.abs(to - from) + 10) * 110);
      const t0 = performance.now();
      el.classList.add("is-counting");
      const step = (now) => {
        if (!el.isConnected) return;
        const p = Math.min(1, (now - t0) / dur);
        const eased = 1 - Math.pow(1 - p, 4);
        if (p < 1) {
          el.innerHTML = paint(Math.round(from + (to - from) * eased));
          requestAnimationFrame(step);
        } else {
          el.innerHTML = finalHtml;
          el.classList.remove("is-counting");
        }
      };
      requestAnimationFrame(step);
    });
  }

  // 场景切换：只有切换视图 / 分类 / 月份时才播放入场错落动画，日常重渲染保持安静
  let sceneKey = "";
  let sceneTimer = null;
  function markScene(key) {
    if (key === sceneKey) return;
    sceneKey = key;
    if (!motionOK()) return;
    document.body.classList.remove("scene-enter");
    void document.body.offsetWidth;
    document.body.classList.add("scene-enter");
    clearTimeout(sceneTimer);
    sceneTimer = setTimeout(() => document.body.classList.remove("scene-enter"), 1500);
  }

  const STAGGER_SELECTORS = [
    ".object-gallery > .obj-card", ".ticket", ".filing-strip", ".clean-table tbody tr", ".signal-tile", ".agenda-row",
    ".vendor-tile", ".sim-row", ".bar-col", ".legend-row", ".attn-row", ".csv-ws-card",
  ];
  function assignStagger(root) {
    if (!root) return;
    STAGGER_SELECTORS.forEach((sel) => {
      root.querySelectorAll(sel).forEach((el, i) => el.style.setProperty("--i", String(Math.min(i, 16))));
    });
  }

  // 卡片 3D 倾斜 + 跟随鼠标的高光；买断密钥卡片额外带一层镭射膜
  function bindTiltEffects() {
    let active = null;
    const reset = (el) => {
      if (!el) return;
      el.classList.remove("is-tilting");
      el.style.removeProperty("--rx");
      el.style.removeProperty("--ry");
    };
    document.addEventListener("pointermove", (e) => {
      if (e.pointerType && e.pointerType !== "mouse") return;
      const card = motionOK() && e.target.closest ? e.target.closest(".obj-card, .mini-artifact") : null;
      if (active && active !== card) reset(active);
      active = card;
      if (!card) return;
      const r = card.getBoundingClientRect();
      const px = (e.clientX - r.left) / r.width;
      const py = (e.clientY - r.top) / r.height;
      const strength = card.classList.contains("mini-artifact") ? 10 : 6;
      card.style.setProperty("--rx", `${((0.5 - py) * strength).toFixed(2)}deg`);
      card.style.setProperty("--ry", `${((px - 0.5) * strength * 1.3).toFixed(2)}deg`);
      card.style.setProperty("--gx", `${(px * 100).toFixed(1)}%`);
      card.style.setProperty("--gy", `${(py * 100).toFixed(1)}%`);
      card.classList.add("is-tilting");
    }, { passive: true });
    document.addEventListener("pointerleave", () => { reset(active); active = null; });
    window.addEventListener("blur", () => { reset(active); active = null; });
  }

  // 顶部导航的滑块：在各个入口之间弹性滑动
  function moveDockGlider(instant) {
    const dock = document.querySelector(".floating-dock");
    const glider = dock && dock.querySelector(".dock-glider");
    const activeBtn = dock && dock.querySelector(".dock-item.active");
    if (!glider || !activeBtn || !activeBtn.offsetWidth) return;
    const jump = instant || !dock.classList.contains("has-glider") || !motionOK();
    if (jump) glider.style.transition = "none";
    glider.style.width = `${activeBtn.offsetWidth}px`;
    glider.style.transform = `translateX(${activeBtn.offsetLeft}px)`;
    if (jump) {
      void glider.offsetWidth;
      glider.style.transition = "";
    }
    dock.classList.add("has-glider");
  }

  // 金库大门：合拢 → 转盘转动 → 在门后切换界面 → 打开
  let doorBusy = false;
  async function playVaultDoor(swap, locking = false) {
    const door = $("vault-door");
    if (!door || !motionOK() || doorBusy) { swap(); return; }
    doorBusy = true;
    try {
      door.dataset.mode = locking ? "lock" : "unlock";
      door.classList.remove("hidden", "closing", "spin", "open");
      void door.offsetWidth;
      door.classList.add("closing");
      await wait(400);
      door.classList.add("spin");
      await wait(480);
      swap();
      door.classList.add("open");
      await wait(680);
    } finally {
      door.classList.add("hidden");
      door.classList.remove("closing", "spin", "open");
      doorBusy = false;
    }
  }

  // 导入时的小纸片：从落点沿弧线飞进左上角的账本胶囊
  function paperTint(name) {
    const ext = (String(name || "").split(".").pop() || "").toLowerCase();
    if (ext === "pdf") return "#e11d48";
    if (["csv", "xlsx", "txt"].includes(ext)) return "#059669";
    if (ext.startsWith("htm") || ["eml", "mhtml", "mht", "xml"].includes(ext)) return "#2563eb";
    if (["png", "jpg", "jpeg", "webp", "bmp", "gif", "heic", "heif"].includes(ext)) return "#7c3aed";
    if (ext === "zip") return "#d97706";
    return "#8a94a6";
  }

  function flyPapersInto(fromX, fromY, files) {
    if (!motionOK()) return;
    const target = $("vault-pill-btn");
    if (!target || !target.offsetParent) return;
    const tr = target.getBoundingClientRect();
    const tx = tr.left + 20;
    const ty = tr.top + tr.height / 2;
    Array.from(files).slice(0, 8).forEach((f, i) => {
      const el = document.createElement("div");
      el.className = "fly-paper";
      el.style.setProperty("--tint", paperTint(f && f.name));
      el.style.left = `${fromX - 13}px`;
      el.style.top = `${fromY - 17}px`;
      document.body.appendChild(el);
      const jitter = (Math.random() - 0.5) * 80;
      const dx = tx - fromX;
      const dy = ty - fromY;
      const r0 = (Math.random() - 0.5) * 36;
      const anim = el.animate([
        { transform: `translate(${jitter * 0.3}px, 8px) rotate(${r0}deg) scale(0.5)`, opacity: 0 },
        { transform: `translate(${jitter}px, -30px) rotate(${r0 * 1.3}deg) scale(1)`, opacity: 1, offset: 0.2 },
        { transform: `translate(${dx * 0.55 + jitter}px, ${dy * 0.55 - 90}px) rotate(${-r0}deg) scale(0.85)`, opacity: 1, offset: 0.62 },
        { transform: `translate(${dx}px, ${dy}px) rotate(${-r0 * 2}deg) scale(0.16)`, opacity: 0.25 },
      ], { duration: 860, delay: i * 90, easing: "cubic-bezier(0.45, 0, 0.55, 1)", fill: "both" });
      anim.onfinish = () => { el.remove(); pulseClass(target, "gulp", 440); };
    });
  }

  function importOriginFor(el) {
    if (!el || !el.offsetParent) return null;
    const r = el.getBoundingClientRect();
    return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
  }

  // 新加入账本的卡片：短暂发光并在必要时滚动到视野内
  function itemIdSet() {
    return new Set((state.workspace?.items || []).map((i) => i.source_id));
  }

  function highlightNewItems(prevIds) {
    if (!prevIds) return;
    const fresh = (state.workspace?.items || []).filter((i) => !prevIds.has(i.source_id));
    if (!fresh.length) return;
    requestAnimationFrame(() => {
      let first = null;
      fresh.forEach((it) => {
        const el = $("ledger-stage").querySelector(`[data-source-id="${CSS.escape(it.source_id)}"]`);
        if (el) {
          pulseClass(el, "just-added", 2300);
          if (!first) first = el;
        }
      });
      if (first && state.activeNav === "assets") {
        const r = first.getBoundingClientRect();
        if (r.top > window.innerHeight - 40 || r.bottom < 80) {
          first.scrollIntoView({ behavior: motionOK() ? "smooth" : "auto", block: "center" });
        }
      }
    });
  }

  function flashButtonSuccess(btn, okText, restoreText) {
    btn.disabled = false;
    btn.classList.add("btn-success");
    btn.innerHTML = `${ICO.check} ${esc(okText)}`;
    setTimeout(() => {
      btn.classList.remove("btn-success");
      btn.textContent = restoreText;
    }, 1400);
  }

  // 主密码“锁芯”：密码越强，顶起的弹子越多
  function passStrengthLevel(p) {
    if (!p) return 0;
    if (p.length < 6) return 1;
    let s = 2;
    if (p.length >= 10) s += 1;
    if (/[a-z]/i.test(p) && /\d/.test(p)) s += 1;
    if (/[^A-Za-z0-9]/.test(p) || (/[a-z]/.test(p) && /[A-Z]/.test(p))) s += 1;
    if (p.length >= 14) s += 1;
    return Math.min(5, s);
  }

  const TUMBLER_LABELS = ["还没设置", "太短了，至少 6 位", "能用，再长一点更好", "还不错", "很牢靠", "固若金汤"];
  function updateTumblers() {
    const meter = $("pass-tumblers");
    if (!meter) return;
    const p = $("create-passphrase").value;
    const c = $("create-passphrase-confirm").value;
    const lvl = passStrengthLevel(p);
    meter.className = `tumbler-meter lvl-${lvl}`;
    meter.querySelectorAll(".tm-pin").forEach((pin, i) => pin.classList.toggle("set", i < lvl));
    $("tm-label").textContent = `锁芯 ${lvl}/5 · ${TUMBLER_LABELS[lvl]}`;
    const match = $("tm-match");
    match.className = "tm-match";
    if (!c) {
      match.textContent = lvl >= 5 ? "这把锁连自己都撬不开，记得保存恢复密钥" : "密码越长，锁芯里顶起的弹子越多";
    } else if (c === p) {
      match.textContent = "两次输入一致 ✓";
      match.classList.add("ok");
    } else if (p.startsWith(c)) {
      match.textContent = "继续输入确认密码…";
    } else {
      match.textContent = "两次输入不一致";
      match.classList.add("bad");
    }
  }

  function celebrateReimburse(sourceId, status) {
    if (!motionOK()) return;
    const sel = CSS.escape(sourceId);
    const btn = document.querySelector(`#ledger-stage [data-reimb-sid="${sel}"]`);
    if (btn) pulseClass(btn, "just-changed", 520);
    if (status !== "reimbursed") return;
    const card = document.querySelector(`#ledger-stage .ticket[data-ticket-sid="${sel}"], #ledger-stage .obj-card[data-source-id="${sel}"]`);
    if (card) {
      const stamp = document.createElement("div");
      stamp.className = "stamp-slam";
      stamp.innerHTML = "已到账<small>REIMBURSED</small>";
      card.appendChild(stamp);
      setTimeout(() => pulseClass(card, "stamp-thud", 360), 240);
      setTimeout(() => stamp.remove(), 1950);
    }
    const item = (state.workspace?.items || []).find((i) => i.source_id === sourceId);
    burstFrom(btn || card, { count: 14, shape: "coin", symbol: coinSymbol(item?.amount_fact?.value?.currency || "CNY") });
  }

  // --- Metric Helpers ---
  function localTodayStr() {
    const d = new Date();
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
  }

  function localCalendarDaysDiff(dateStr) {
    if (!dateStr || !/^\d{4}-\d{2}-\d{2}$/.test(dateStr)) return null;
    const [y, m, d] = dateStr.split("-").map(Number);
    const now = new Date();
    const targetUtc = Date.UTC(y, m - 1, d);
    const todayUtc = Date.UTC(now.getFullYear(), now.getMonth(), now.getDate());
    return Math.round((targetUtc - todayUtc) / 86400000);
  }

  function maskLicenseKey(key) {
    const s = String(key || "").trim();
    if (!s) return "";
    return s.length <= 4 ? "••••" : `•••• · •••• · ${s.slice(-4)}`;
  }

  function periodProgressInfo(perVal) {
    if (!perVal || !perVal.period_start || !perVal.period_end) return null;
    const s = new Date(`${perVal.period_start}T00:00:00`);
    const e = new Date(`${perVal.period_end}T00:00:00`);
    if (isNaN(s.getTime()) || isNaN(e.getTime()) || e <= s) return null;
    const daysLeft = localCalendarDaysDiff(perVal.period_end);
    const totalDays = Math.max(1, Math.round((e - s) / 86400000));
    const elapsedDays = totalDays - daysLeft;
    const pct = Math.max(0, Math.min(100, Math.round((elapsedDays / totalDays) * 100)));
    const statusLabel = daysLeft > 0 ? `本期还剩 ${daysLeft} 天` : `账单期截至 ${perVal.period_end}`;
    return { pct, periodEnded: daysLeft <= 0, range: `${perVal.period_start} — ${perVal.period_end}`, statusLabel };
  }

  function warrantyInfo(buyDate, warrantyEnd) {
    const daysLeft = localCalendarDaysDiff(warrantyEnd);
    if (daysLeft === null) return null;
    let remPct = daysLeft <= 0 ? 0 : 65;
    if (buyDate && /^\d{4}-\d{2}-\d{2}$/.test(buyDate)) {
      const start = new Date(`${buyDate}T00:00:00`);
      const end = new Date(`${warrantyEnd}T00:00:00`);
      if (!isNaN(start.getTime()) && !isNaN(end.getTime()) && end > start) {
        const totalDays = Math.max(1, Math.round((end - start) / 86400000));
        remPct = Math.max(0, Math.min(100, Math.round((daysLeft / totalDays) * 100)));
      }
    }
    const color = daysLeft < 0 ? "var(--ink-3)" : daysLeft <= 60 ? "var(--amber)" : "var(--iris)";
    const statusLabel = daysLeft > 0 ? `保修剩 ${daysLeft} 天` : daysLeft === 0 ? "今日到期" : `已过保 ${Math.abs(daysLeft)} 天`;
    const shortTag = daysLeft > 0 ? `${daysLeft}d` : "完";
    return { daysLeft, remPct, color, statusLabel, shortTag, warrantyEnd };
  }

  function costPerDayInfo(buyDate, currency, amountText) {
    if (!buyDate || !/^\d{4}-\d{2}-\d{2}$/.test(buyDate) || !amountText) return null;
    const diff = localCalendarDaysDiff(buyDate);
    if (diff === null || diff > 0) return null;
    const daysUsed = Math.max(1, -diff);
    const cents = amountToCents(amountText);
    if (cents <= 0) return null;
    const perDayCents = Math.max(1, Math.round(cents / daysUsed));
    return { daysUsed, perDayText: formatMoneyShort(currency, centsToText(perDayCents)) };
  }

  function renderRingGauge(pct, color, label) {
    const r = 17;
    const circ = 2 * Math.PI * r;
    const dash = Math.max(2, (Math.max(0, Math.min(100, pct)) / 100) * circ);
    return `
      <div class="ring-gauge">
        <svg width="44" height="44" viewBox="0 0 44 44">
          <circle cx="22" cy="22" r="${r}" fill="none" stroke="var(--recessed)" stroke-width="4" />
          <circle class="rg-progress" cx="22" cy="22" r="${r}" fill="none" stroke="${color}" stroke-width="4" stroke-linecap="round" stroke-dasharray="${dash.toFixed(1)} ${circ.toFixed(1)}" />
        </svg>
        <div class="ring-gauge-lbl" style="color:${color}">${esc(label)}</div>
      </div>
    `;
  }

  function renderTickMeter(pct, expired) {
    const total = 24;
    const filled = Math.max(1, Math.round((pct / 100) * total));
    const cls = expired ? "filled muted" : "filled blue";
    let html = `<div class="tick-meter">`;
    for (let i = 0; i < total; i++) {
      html += `<span class="tick-bar ${i < filled ? cls : ""}" style="--t:${i}"></span>`;
    }
    html += `</div>`;
    return html;
  }

  async function copyLicenseKey(vendor, key, btnEl) {
    try {
      await navigator.clipboard.writeText(key);
      if (btnEl) {
        const plateText = btnEl.closest(".serial-plate")?.querySelector("span");
        if (plateText) scrambleText(plateText, maskLicenseKey(key), 620);
        const orig = btnEl.innerHTML;
        btnEl.classList.add("copied");
        btnEl.innerHTML = `${ICO.check} 已复制`;
        setTimeout(() => { btnEl.classList.remove("copied"); btnEl.innerHTML = orig; }, 1600);
      }
      showToast("已复制密钥", "ok");
    } catch (_) {
      showToast("复制失败，请点开详情手动复制", "error");
    }
  }

  async function cycleReimburseStatus(sourceId, currentStatus) {
    const cur = REIMBURSE_META[currentStatus] ? currentStatus : "pending";
    await setReimburseStatus(sourceId, REIMBURSE_META[cur].next);
  }

  async function setReimburseStatus(sourceId, next) {
    try {
      const snap = await api("POST", "/api/sources/reimburse", { source_id: sourceId, reimburse_status: next, today: localTodayStr() });
      state.workspace = snap;
      renderWorkspace();
      celebrateReimburse(sourceId, next);
      showToast(next === "reimbursed" ? "啪！盖章到账，这笔钱回来了" : `已移到「${REIMBURSE_META[next].label}」`, "ok");
    } catch (err) {
      showToast(err.message, "error");
    }
  }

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

  // --- Asset grouping & First-Class Subscription Plans (1B) ---
  const RECURRING_MONTHLY = {
    monthly: 1,
    quarterly: 1 / 3,
    semi_annual: 1 / 6,
    yearly: 1 / 12,
    biennial: 1 / 24,
    weekly: 52 / 12,
  };
  const RECURRING_YEARLY = {
    monthly: 12,
    quarterly: 4,
    semi_annual: 2,
    yearly: 1,
    biennial: 0.5,
    weekly: 52,
  };

  function cycleSpecFromBillingCycle(cycle, unit, count) {
    const cnt = Math.max(1, Math.round(Number(count) || 1));
    if (cycle === "custom" && ["day", "week", "month", "year"].includes(unit)) {
      return { unit, count: cnt };
    }
    if (cycle === "weekly") return { unit: "week", count: 1 };
    if (cycle === "monthly") return { unit: "month", count: 1 };
    if (cycle === "quarterly") return { unit: "month", count: 3 };
    if (cycle === "semi_annual") return { unit: "month", count: 6 };
    if (cycle === "yearly") return { unit: "year", count: 1 };
    if (cycle === "biennial") return { unit: "year", count: 2 };
    if (["day", "week", "month", "year"].includes(unit)) return { unit, count: cnt };
    return null;
  }

  function cyclesPerMonthForSpec(spec) {
    if (!spec) return 0;
    const n = Math.max(1, spec.count || 1);
    if (spec.unit === "month") return 1 / n;
    if (spec.unit === "year") return 1 / (12 * n);
    if (spec.unit === "week") return (52 / 12) / n;
    if (spec.unit === "day") return (365 / 12) / n;
    return 0;
  }

  function cyclesPerYearForSpec(spec) {
    if (!spec) return 0;
    const n = Math.max(1, spec.count || 1);
    if (spec.unit === "month") return 12 / n;
    if (spec.unit === "year") return 1 / n;
    if (spec.unit === "week") return 52 / n;
    if (spec.unit === "day") return 365 / n;
    return 0;
  }

  function itemDate(it) {
    return it.annotation?.bill_date || it.period_fact?.value?.period_start || "";
  }

  function compareItemsNewestFirst(a, b) {
    const dCmp = itemDate(b).localeCompare(itemDate(a));
    if (dCmp !== 0) return dCmp;
    const tA = Number(a.latest_recorded_at || a.recorded_at || 0);
    const tB = Number(b.latest_recorded_at || b.recorded_at || 0);
    if (tB !== tA) return tB - tA;
    return String(b.source_id || "").localeCompare(String(a.source_id || ""));
  }

  function isoOf(d) {
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
  }

  function addDaysIso(iso, days) {
    if (!iso || !/^\d{4}-\d{2}-\d{2}$/.test(iso)) return "";
    const [y, m, d] = iso.split("-").map(Number);
    return isoOf(new Date(y, m - 1, d + days));
  }

  function shiftCadence(iso, unit, count, steps) {
    if (!iso || !/^\d{4}-\d{2}-\d{2}$/.test(iso)) return "";
    const [y, m, d] = iso.split("-").map(Number);
    const n = Math.max(1, Math.round(Number(count) || 1)) * steps;
    if (unit === "day") return isoOf(new Date(y, m - 1, d + n));
    if (unit === "week") return isoOf(new Date(y, m - 1, d + 7 * n));
    const months = unit === "year" ? 12 * n : n;
    const total = y * 12 + (m - 1) + months;
    const ny = Math.floor(total / 12);
    const nm = ((total % 12) + 12) % 12;
    const dim = new Date(ny, nm + 1, 0).getDate();
    return isoOf(new Date(ny, nm, Math.min(d, dim)));
  }

  function shiftDate(iso, cycle, n, unit, count) {
    const spec = cycleSpecFromBillingCycle(cycle, unit, count);
    if (!spec) return iso;
    return shiftCadence(iso, spec.unit, spec.count, n);
  }

  function activePhaseForDate(sub, isoDate) {
    const phases = Array.isArray(sub?.phases) ? sub.phases : [];
    if (!phases.length) {
      if (sub?.upcoming_amount_text && sub?.upcoming_currency) {
        return { phase_kind: "regular", amount_text: sub.upcoming_amount_text, amount_cents: sub.upcoming_amount_cents || amountToCents(sub.upcoming_amount_text), currency: sub.upcoming_currency };
      }
      return null;
    }
    const sorted = [...phases].sort((a, b) => (a.phase_order ?? 0) - (b.phase_order ?? 0));
    const anchor = sub.anchor_date || sorted[0].starts_on || localTodayStr();
    const spec = cycleSpecFromBillingCycle(sub.billing_cycle, sub.cadence_unit, sub.cadence_count) || { unit: "month", count: 1 };
    let cursor = anchor;
    for (let i = 0; i < sorted.length; i++) {
      const p = sorted[i];
      const pStart = p.starts_on || cursor;
      let pEnd = p.ends_on || "";
      if (!pEnd && Number(p.cycle_count) > 0 && pStart && /^\d{4}-\d{2}-\d{2}$/.test(pStart)) {
        // ends_on is exclusive boundary of the last cycle when stepping by cycle_count
        pEnd = addDaysIso(shiftCadence(pStart, spec.unit, spec.count, Number(p.cycle_count)), -1);
      }
      const nextPhase = sorted[i + 1];
      if (nextPhase?.starts_on && isoDate >= nextPhase.starts_on) {
        cursor = nextPhase.starts_on;
        continue;
      }
      if (pEnd && isoDate > pEnd && nextPhase) {
        cursor = addDaysIso(pEnd, 1);
        continue;
      }
      return { ...p, is_stepup: i > 0 && sorted[0].phase_kind !== "regular" };
    }
    const last = sorted[sorted.length - 1];
    return { ...last, is_stepup: sorted.length > 1 && sorted[0].phase_kind !== "regular" };
  }

  function estimatePhased12Months(spec, anchorDate, phases, shareRatio = 1) {
    if (!spec || !anchorDate || !/^\d{4}-\d{2}-\d{2}$/.test(anchorDate) || !phases.length) return null;
    const endHorizon = shiftCadence(anchorDate, "year", 1, 1);
    let totalCents = 0;
    let chargeCount = 0;
    let stepDate = "";
    const p0 = phases[0];
    const p1 = phases[1] || null;
    if (p0 && p1) {
      if (p1.starts_on) stepDate = p1.starts_on;
      else if (p0.ends_on) stepDate = addDaysIso(p0.ends_on, 1);
      else if (Number(p0.cycle_count) > 0) stepDate = shiftCadence(anchorDate, spec.unit, spec.count, Number(p0.cycle_count));
    }
    let d = anchorDate;
    for (let step = 0; step < 400 && d < endHorizon; step++) {
      let ph = p0;
      if (p1) {
        if (Number(p0.cycle_count) > 0 && !p0.ends_on && !p1.starts_on) {
          ph = step < Number(p0.cycle_count) ? p0 : p1;
        } else if (stepDate && d >= stepDate) {
          ph = p1;
        }
      }
      const c = amountToCents(ph?.amount_text);
      totalCents += Math.round(c * shareRatio);
      chargeCount += 1;
      d = shiftCadence(anchorDate, spec.unit, spec.count, step + 1);
    }
    return { totalCents, chargeCount, stepDate };
  }

  // 消费后端 1B 订阅计划字段，若为旧记录则以修复 Day-0 与月末偏移后的兜底逻辑计算
  function nextRenewalInfo(item, sub) {
    if (sub) {
      const st = sub.lifecycle_status || "active";
      if (st === "cancelled" || st === "paused") {
        return { inactive: true, status: st, cancelDate: sub.cancel_effective_date || null, fromPlan: true };
      }
      if (sub.next_billing_date && /^\d{4}-\d{2}-\d{2}$/.test(sub.next_billing_date)) {
        const daysLeft = typeof sub.days_until_next === "number"
          ? sub.days_until_next
          : localCalendarDaysDiff(sub.next_billing_date);
        return {
          stale: Boolean(sub.is_stale),
          date: sub.next_billing_date,
          daysLeft,
          pct: typeof sub.cycle_progress_pct === "number" ? sub.cycle_progress_pct : 50,
          fromPlan: true,
          autoRenew: sub.auto_renew !== false,
          status: st,
          cancelDate: sub.cancel_effective_date || null,
          last: sub.anchor_date || item?.period_fact?.value?.period_end || item?.annotation?.bill_date || "",
        };
      }
      if (st === "cancel_at_period_end" && sub.cancel_effective_date) {
        const daysLeft = localCalendarDaysDiff(sub.cancel_effective_date);
        return {
          stale: false,
          date: sub.cancel_effective_date,
          daysLeft,
          pct: daysLeft <= 0 ? 100 : 75,
          fromPlan: true,
          autoRenew: false,
          status: st,
          cancelDate: sub.cancel_effective_date,
        };
      }
    }
    const ann = item?.annotation || {};
    const cycle = ann.billing_cycle;
    const spec = cycleSpecFromBillingCycle(cycle);
    if (!spec) return null;
    const per = item.period_fact?.value;
    const today = localTodayStr();
    // 若发票写明了完整覆盖期（如 11-01 至 11-30），下期扣费日为 period_end + 1 天（12-01）
    const usingPeriodEnd = Boolean(per?.period_end && /^\d{4}-\d{2}-\d{2}$/.test(per.period_end));
    const anchor = usingPeriodEnd
      ? (per.period_start && per.period_end >= per.period_start ? addDaysIso(per.period_end, 1) : per.period_end)
      : (ann.bill_date || per?.period_start);
    if (!anchor || !/^\d{4}-\d{2}-\d{2}$/.test(anchor)) return null;
    let date = anchor;
    let steps = 0;
    // 修复 Day-0 bug：当无显式 period_end 且 bill_date == 今天时，自动推至下一周期
    if (!usingPeriodEnd) {
      while (date <= today && steps < 600) { steps += 1; date = shiftCadence(anchor, spec.unit, spec.count, steps); }
    } else {
      while (date < today && steps < 600) { steps += 1; date = shiftCadence(anchor, spec.unit, spec.count, steps); }
    }
    if (steps > 2 && usingPeriodEnd) return { stale: true, last: per.period_end };
    const prev = shiftCadence(date, spec.unit, spec.count, -1);
    const daysLeft = localCalendarDaysDiff(date);
    const span = Math.max(1, localCalendarDaysDiff(date) - localCalendarDaysDiff(prev));
    const pct = Math.max(0, Math.min(100, Math.round(((span - daysLeft) / span) * 100)));
    return { stale: false, date, daysLeft, pct, autoRenew: true, status: "active" };
  }

  function subscriptionIdentityKey(it) {
    const ann = it.annotation || {};
    const amt = it.amount_fact?.value;
    return [
      "subscription",
      (ann.vendor || it.display_name || "").trim().toLowerCase(),
      (ann.plan_name || "").trim().toLowerCase(),
      (ann.account_label || "").trim().toLowerCase(),
      ann.billing_cycle || "",
      amt?.currency || "",
    ].join("|");
  }

  function subscriptionOfItem(itemOrId) {
    const sid = typeof itemOrId === "string" ? itemOrId : itemOrId?.source_id;
    const subId = typeof itemOrId === "object" ? itemOrId?.subscription_id : null;
    if (subId && state.subscriptionsById.has(subId)) return state.subscriptionsById.get(subId);
    if (sid && state.subscriptionBySourceId.has(sid)) return state.subscriptionBySourceId.get(sid);
    return null;
  }

  function buildAssetGroups(ws) {
    const itemsById = new Map();
    for (const it of ws.items || []) itemsById.set(it.source_id, it);

    const groups = [];
    const consumedSourceIds = new Set();

    // 1. 优先用后端一等订阅计划 `ws.subscriptions` 构建分组
    for (const sub of ws.subscriptions || []) {
      const linked = [];
      for (const sid of sub.linked_source_ids || []) {
        const it = itemsById.get(sid);
        if (it && !it.status_flags?.is_csv_statement) {
          linked.push(it);
          consumedSourceIds.add(sid);
        }
      }
      if (sub.latest_source_id && !consumedSourceIds.has(sub.latest_source_id)) {
        const it = itemsById.get(sub.latest_source_id);
        if (it && !it.status_flags?.is_csv_statement) {
          linked.push(it);
          consumedSourceIds.add(sub.latest_source_id);
        }
      }
      linked.sort(compareItemsNewestFirst);
      const latest = (sub.latest_source_id && itemsById.get(sub.latest_source_id)) || linked[0] || null;
      if (!latest) continue; // 无关联 source 的纯计划留待视图按需处理
      const curPhaseAmt = sub.current_phase?.amount_text;
      const hasCurPhaseAmt = curPhaseAmt != null && String(curPhaseAmt).trim() !== "";
      const cur = (hasCurPhaseAmt ? sub.current_phase?.currency : null) || sub.upcoming_currency || latest.amount_fact?.value?.currency || "CNY";
      const amtText = hasCurPhaseAmt
        ? String(curPhaseAmt)
        : (sub.upcoming_amount_text || latest.amount_fact?.value?.amount_text || "");
      const isInactive = sub.lifecycle_status === "cancelled" || sub.lifecycle_status === "paused";
      const monthlyCents = typeof sub.monthly_equiv_current_cents === "number" ? sub.monthly_equiv_current_cents : 0;
      const monthlyRegularCents = typeof sub.monthly_equiv_regular_cents === "number" ? sub.monthly_equiv_regular_cents : monthlyCents;
      const forward12mCents = typeof sub.forward_12m_cents === "number" ? sub.forward_12m_cents : monthlyCents * 12;

      groups.push({
        key: `sub|${sub.subscription_id}`,
        subscriptionId: sub.subscription_id,
        sub,
        kind: "subscription",
        items: linked.length ? linked : [latest],
        latest,
        cycle: sub.billing_cycle || latest.annotation?.billing_cycle || "monthly",
        amount: amtText ? { currency: cur, amount_text: amtText } : (latest.amount_fact?.value || null),
        currency: cur,
        cents: amtText ? amountToCents(amtText) : 0,
        renewal: nextRenewalInfo(latest, sub),
        monthlyCents: isInactive ? 0 : monthlyCents,
        monthlyRegularCents: isInactive ? 0 : monthlyRegularCents,
        yearlyCents: isInactive ? 0 : forward12mCents,
        forward12mCents: isInactive ? 0 : forward12mCents,
        isActive: !isInactive,
      });
    }

    // 2. 其余非订阅资产或旧库未关联订阅的兜底分组
    const map = new Map();
    for (const it of ws.items || []) {
      if (it.status_flags?.is_csv_statement) continue;
      if (consumedSourceIds.has(it.source_id)) continue;
      const ann = it.annotation || {};
      const kind = ann.asset_kind || "general";
      const key = kind === "subscription"
        ? subscriptionIdentityKey(it)
        : `${kind}|${it.source_id}`;
      if (!map.has(key)) map.set(key, { key, kind, items: [] });
      map.get(key).items.push(it);
    }

    for (const g of map.values()) {
      g.items.sort(compareItemsNewestFirst);
      const latest = g.items[0];
      g.latest = latest;
      g.sub = null;
      g.cycle = latest.annotation?.billing_cycle || "unknown";
      g.amount = latest.amount_fact?.value || null;
      g.currency = g.amount?.currency || "CNY";
      g.cents = g.amount ? amountToCents(g.amount.amount_text) : 0;
      g.renewal = g.kind === "subscription" ? nextRenewalInfo(latest, null) : null;
      const spec = cycleSpecFromBillingCycle(g.cycle);
      const mCents = g.kind === "subscription" && g.amount && spec ? Math.round(g.cents * cyclesPerMonthForSpec(spec)) : 0;
      const yCents = g.kind === "subscription" && g.amount && spec ? Math.round(g.cents * cyclesPerYearForSpec(spec)) : 0;
      g.monthlyCents = mCents;
      g.monthlyRegularCents = mCents;
      g.yearlyCents = yCents;
      g.forward12mCents = yCents;
      g.isActive = g.kind === "subscription";
      groups.push(g);
    }

    return groups;
  }

  function groupOfItem(sourceId) {
    return (state.groups || []).find((g) => g.items.some((i) => i.source_id === sourceId)) || null;
  }

  // 每月/未来12月折算：分币种明细 + 归一主币种汇总
  function recurringTotals(groups) {
    const out = {};
    (groups || []).forEach((g) => {
      if (g.kind !== "subscription" || !g.isActive) return;
      if (!g.monthlyCents && !g.monthlyRegularCents && !g.forward12mCents) return;
      const cur = g.currency || g.amount?.currency;
      if (!cur) return;
      if (!out[cur]) out[cur] = { monthly: 0, regularMonthly: 0, yearly: 0 };
      out[cur].monthly += g.monthlyCents || 0;
      out[cur].regularMonthly += g.monthlyRegularCents || g.monthlyCents || 0;
      out[cur].yearly += g.forward12mCents || g.yearlyCents || 0;
    });
    return Object.entries(out)
      .map(([cur, v]) => [cur, v.monthly, v.yearly, v.regularMonthly])
      .sort((a, b) => b[1] - a[1]);
  }

  function normalizedRecurringSummary(groups, baseCur) {
    const totals = recurringTotals(groups);
    const normM = sumNormalizedEntries(totals.map(([c, m]) => [c, m]), baseCur);
    const normRegM = sumNormalizedEntries(totals.map(([c, , , rm]) => [c, rm]), baseCur);
    const normY = sumNormalizedEntries(totals.map(([c, , y]) => [c, y]), baseCur);
    const skippedCurs = [...new Set([...normM.skippedCurs, ...normRegM.skippedCurs, ...normY.skippedCurs])];
    return {
      totals,
      currentMonthlyCents: normM.totalCents,
      regularMonthlyCents: normRegM.totalCents,
      forward12mCents: normY.totalCents,
      hasForeign: normM.foreignConverted || normRegM.foreignConverted || normY.foreignConverted,
      skippedCurs,
    };
  }

  function reimbStatusOf(it) {
    const ann = it.annotation || {};
    if (ann.reimburse_status && ann.reimburse_status !== "none") return ann.reimburse_status;
    return ann.asset_kind === "reimbursable" ? "pending" : null;
  }

  function relDayLabel(days) {
    if (days === 0) return "今天";
    if (days === 1) return "明天";
    if (days < 0) return `${-days} 天前`;
    return `${days} 天后`;
  }

  function moneyListText(byCur) {
    return Object.entries(byCur).filter(([, c]) => c > 0).map(([cur, c]) => formatMoneyShort(cur, centsToText(c))).join(" + ");
  }

  // --- Reimbursements: three-column kanban with drag & drop ---
  const KANBAN_COLS = [
    { status: "pending", label: "待报销", pill: "amber" },
    { status: "submitted", label: "已提交", pill: "blue" },
    { status: "reimbursed", label: "已到账", pill: "green" },
  ];

  function renderReimburseKanban(list, stage) {
    const items = list.filter((it) => reimbStatusOf(it));
    const targetCur = effectiveFxTarget(state.workspace);
    const ticket = (it) => {
      const ann = it.annotation || {};
      const a = it.amount_fact?.value;
      const st = reimbStatusOf(it);
      const brand = brandStyleFor(ann.vendor || it.display_name);
      const nextSt = REIMBURSE_META[st].next;
      const equiv = a?.amount_text ? formatNormalizedEquiv(a.currency, a.amount_text, targetCur) : "";
      return `
        <article class="ticket" tabindex="0" role="button" draggable="true" data-ticket-sid="${esc(it.source_id)}" data-source-id="${esc(it.source_id)}">
          <div class="tk-top">
            <span class="brand-badge brand-badge-sm" style="background:${brand.bg}">${esc(brand.mark)}</span>
            <span class="tk-name"><strong>${esc(ann.vendor || it.display_name)}</strong><small>${esc(ann.plan_name || ann.category || "")}</small></span>
          </div>
          <div class="tk-amt sensitive num">${a?.amount_text ? renderEditorialMoney(a.currency, a.amount_text, !CURRENCY_SYMBOLS[a.currency]) : "缺少金额"}${equiv ? `<span class="tk-equiv">${esc(equiv)}</span>` : ""}</div>
          <div class="tk-meta">${esc([ann.bill_date, ann.notes].filter(Boolean).join(" · ").slice(0, 48))}</div>
          <div class="tk-perf"></div>
          <div class="tk-foot">
            <span class="sensitive">${esc(ann.account_label || "未分组")}</span>
            ${st !== "reimbursed" ? `<button type="button" class="tk-next" data-reimb-sid="${esc(it.source_id)}" data-reimb-cur="${esc(st)}">${esc(REIMBURSE_META[nextSt].label)} ${ICO.arrowRight}</button>` : `<span class="tk-done">${ICO.check} 已到账</span>`}
          </div>
        </article>`;
    };
    const colsHtml = KANBAN_COLS.map((col) => {
      const colItems = items.filter((it) => reimbStatusOf(it) === col.status);
      const sum = {};
      colItems.forEach((it) => { const a = it.amount_fact?.value; if (a?.amount_text) sum[a.currency] = (sum[a.currency] || 0) + amountToCents(a.amount_text); });
      const entries = Object.entries(sum).filter(([, c]) => c > 0);
      const norm = sumNormalizedEntries(entries, targetCur);
      const sumDisp = norm.convertedCount > 0
        ? `${norm.foreignConverted ? "≈ " : ""}${formatMoneyShort(targetCur, centsToText(norm.totalCents))}`
        : moneyListText(sum);
      const rawTip = norm.foreignConverted ? `原币种：${moneyListText(sum)}` : "";
      return `
        <section class="kb-col" data-kb-status="${col.status}">
          <header class="kb-head">
            <span class="micro-pill ${col.pill}">${col.label}</span>
            <span class="kb-sum sensitive" ${rawTip ? `title="${esc(rawTip)}"` : ""}>${esc(sumDisp)}</span>
            <span class="kb-n">${colItems.length}</span>
          </header>
          <div class="kb-list">${colItems.map(ticket).join("") || `<div class="kb-empty">拖到这里</div>`}</div>
        </section>`;
    }).join("");
    stage.innerHTML = `<div class="kb-board">${colsHtml}</div>`;
    bindStageActions(stage);

    stage.querySelectorAll(".ticket").forEach((t) => {
      t.addEventListener("dragstart", (e) => {
        state.internalDrag = true;
        e.dataTransfer.effectAllowed = "move";
        e.dataTransfer.setData("text/plain", t.getAttribute("data-ticket-sid"));
        requestAnimationFrame(() => t.classList.add("dragging"));
      });
      t.addEventListener("dragend", () => {
        state.internalDrag = false;
        t.classList.remove("dragging");
        stage.querySelectorAll(".kb-col").forEach((c) => c.classList.remove("drop-hot"));
      });
    });
    stage.querySelectorAll(".kb-col").forEach((col) => {
      col.addEventListener("dragover", (e) => { if (!state.internalDrag) return; e.preventDefault(); col.classList.add("drop-hot"); });
      col.addEventListener("dragleave", (e) => { if (!col.contains(e.relatedTarget)) col.classList.remove("drop-hot"); });
      col.addEventListener("drop", (e) => {
        if (!state.internalDrag) return;
        e.preventDefault();
        e.stopPropagation();
        col.classList.remove("drop-hot");
        const sid = e.dataTransfer.getData("text/plain");
        const target = col.getAttribute("data-kb-status");
        const it = (state.workspace?.items || []).find((i) => i.source_id === sid);
        if (it && reimbStatusOf(it) !== target) setReimburseStatus(sid, target);
      });
    });
  }

  function renewalSortScore(it) {
    const ann = it.annotation || {};
    const kind = ann.asset_kind || "general";
    if (kind === "subscription") {
      const g = groupOfItem(it.source_id);
      const sub = g?.sub || subscriptionOfItem(it);
      if (sub && (sub.lifecycle_status === "cancelled" || sub.lifecycle_status === "paused")) return 999990;
      const r = g?.renewal || nextRenewalInfo(it, sub);
      if (r && !r.inactive && !r.stale && typeof r.daysLeft === "number") return r.daysLeft;
      if (sub?.phase_transition_date) {
        const d = localCalendarDaysDiff(sub.phase_transition_date);
        if (d !== null) return d;
      }
      return 999900;
    }
    if (kind === "hardware" && ann.warranty_end) {
      const w = localCalendarDaysDiff(ann.warranty_end);
      if (w !== null && w >= 0) return w + 5000;
    }
    return 999950;
  }

  function filteredItems(ws) {
    const q = state.searchQuery.trim().toLowerCase();
    const list = (ws.items || []).filter((item) => {
      const ann = item.annotation || {};
      const amtVal = item.amount_fact ? item.amount_fact.value : null;
      const flags = item.status_flags || {};
      const kind = ann.asset_kind || "general";

      if (state.collection === "subscription" && kind !== "subscription") return false;
      if (state.collection === "license" && kind !== "license") return false;
      if (state.collection === "hardware" && kind !== "hardware") return false;
      if (state.collection === "reimbursable") {
        if (kind !== "reimbursable" && (!ann.reimburse_status || ann.reimburse_status === "none")) return false;
      }
      if (state.collection === "csv" && !flags.is_csv_statement) return false;

      if (state.accountFilter === UNGROUPED_ACCOUNT) {
        if ((ann.account_label || "").trim() !== "") return false;
      } else if (state.accountFilter && (ann.account_label || "") !== state.accountFilter) {
        return false;
      }
      if (state.currencyFilter && (!amtVal || amtVal.currency !== state.currencyFilter)) return false;
      if (state.categoryFilter && (ann.category || "未分类") !== state.categoryFilter) return false;

      if (q) {
        const sub = subscriptionOfItem(item);
        const hay = [
          ann.vendor, ann.plan_name, ann.account_label, ann.category,
          ann.notes, ann.license_scope, ann.warranty_end, item.display_name,
          item.mail_account_label, sub?.vendor, sub?.plan_name, sub?.notes,
          amtVal ? `${amtVal.currency} ${amtVal.amount_text}` : "",
        ].filter(Boolean).join(" ").toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });

    if (state.sortOrder === "renewal_asc") {
      list.sort((a, b) => renewalSortScore(a) - renewalSortScore(b));
    } else if (state.sortOrder === "amount_desc") {
      const targetCur = effectiveBaseCurrency(ws);
      const sortVal = (it) => {
        const v = it.amount_fact?.value;
        if (!v?.amount_text) return -1;
        const c = amountToCents(v.amount_text);
        const nc = convertCents(c, v.currency, targetCur);
        return nc !== null ? nc : c;
      };
      list.sort((a, b) => sortVal(b) - sortVal(a));
    } else if (state.sortOrder === "date_desc") {
      list.sort(compareItemsNewestFirst);
    }
    return list;
  }

  // --- View A: Editorial Hero + Tactile Object Gallery ---
  function renderAssetsPane(ws) {
    if (state.activeNav === "assets") markScene(`assets|${state.collection}|${state.viewMode}`);
    const demoCount = ws.vault?.demo_count || 0;
    const demoBar = $("demo-notice-bar");
    if (demoCount > 0) {
      $("demo-notice-msg").textContent = `当前有 ${demoCount} 条示例数据，可随时清除，不会影响你自己的账单。`;
      demoBar.classList.remove("hidden");
    } else {
      demoBar.classList.add("hidden");
    }

    const hasItems = (ws.items || []).length > 0;
    $("collection-bar").classList.toggle("hidden", !hasItems);
    renderEditorialHero(ws);

    document.querySelectorAll("[data-collection]").forEach((b) => {
      b.classList.toggle("active", b.getAttribute("data-collection") === state.collection);
    });
    document.querySelectorAll("[data-view-mode]").forEach((b) => {
      b.classList.toggle("active", b.getAttribute("data-view-mode") === state.viewMode);
    });
    const viewToggleEl = document.querySelector(".view-toggle");
    if (viewToggleEl) viewToggleEl.classList.toggle("hidden", state.collection === "csv");
    syncAccountDropdown(ws);

    // Active filter chips
    const chips = [];
    if (state.accountFilter === UNGROUPED_ACCOUNT) chips.push(`<span class="active-chip">账号：未分组 <button type="button" data-clear-f="account">×</button></span>`);
    if (state.categoryFilter) chips.push(`<span class="active-chip">分类：${esc(state.categoryFilter)} <button type="button" data-clear-f="category">×</button></span>`);
    if (state.currencyFilter) chips.push(`<span class="active-chip">币种：${esc(state.currencyFilter)} <button type="button" data-clear-f="currency">×</button></span>`);
    const chipBox = $("active-filter-chips");
    chipBox.innerHTML = chips.join("");
    chipBox.querySelectorAll("[data-clear-f]").forEach((b) => {
      b.addEventListener("click", () => {
        const k = b.getAttribute("data-clear-f");
        if (k === "account") state.accountFilter = "";
        if (k === "category") state.categoryFilter = "";
        if (k === "currency") state.currencyFilter = "";
        renderAssetsPane(ws);
      });
    });

    const stage = $("ledger-stage");
    const list = filteredItems(ws);

    if (list.length === 0) {
      if (!hasItems) {
        stage.innerHTML = `
          <div class="empty-gallery">
            ${VAULT_ART}
            <h3>小金库还空着</h3>
            <p>把 PDF 发票、邮件 HTML / EML、支付宝 / 微信 CSV / XLSX 或收据截图拖进窗口，它们会一张张飞进来；也可以直接手动记一笔。</p>
            <div class="btn-row" style="justify-content:center">
              <button type="button" id="btn-empty-import" class="btn btn-ink btn-sm">选择文件导入</button>
              <button type="button" id="btn-empty-manual" class="btn btn-soft btn-sm">记一笔</button>
              <button type="button" id="btn-load-demo-pack" class="btn btn-ghost btn-sm">加载示例数据（可随时清除）</button>
            </div>
          </div>
        `;
        $("btn-empty-import").addEventListener("click", (e) => {
          state.importOrigin = importOriginFor(e.currentTarget);
          $("file-picker-input").click();
        });
        $("btn-empty-manual").addEventListener("click", openManualModal);
        const demoBtn = $("btn-load-demo-pack");
        demoBtn.addEventListener("click", async () => {
          demoBtn.disabled = true;
          demoBtn.textContent = "加载中…";
          try {
            const snap = await api("POST", "/api/import-demo-pack", { today: localTodayStr() });
            state.workspace = snap;
            renderWorkspace();
            launchConfetti({ count: 80 });
            showToast("示例数据已就位，顶部可随时清除", "ok");
          } catch (err) {
            showToast(err.message, "error");
            demoBtn.disabled = false;
            demoBtn.textContent = "加载示例数据（可随时清除）";
          }
        });
      } else {
        stage.innerHTML = `
          <div class="empty-gallery">
            <h3>没有找到匹配的记录</h3>
            <p>换个关键词，或者切回「全部」查看。</p>
            <button type="button" id="btn-reset-filters" class="btn btn-soft btn-sm">查看全部</button>
          </div>
        `;
        $("btn-reset-filters").addEventListener("click", () => {
          state.searchQuery = "";
          $("search-box").value = "";
          state.accountFilter = "";
          state.currencyFilter = "";
          state.categoryFilter = "";
          state.collection = "all";
          renderWorkspace();
        });
      }
      return;
    }

    if (state.collection === "csv") {
      renderCsvWorkspace(list, stage);
    } else if (state.collection === "reimbursable" && state.viewMode === "cards") {
      renderReimburseKanban(list, stage);
    } else if (state.viewMode === "cards") {
      renderObjectGallery(list, stage);
    } else {
      renderTableView(list, stage);
    }
    assignStagger(stage);
  }

  function renderFocusedContextStrip(ws, hero) {
    const items = ws.items || [];
    const col = state.collection;
    const baseCur = effectiveBaseCurrency(ws);
    const fmtNormPair = (byCur, suffix = "") => {
      const entries = Object.entries(byCur).filter(([, c]) => c > 0);
      if (!entries.length) return { main: "—", sub: "" };
      const res = sumNormalizedEntries(entries, baseCur);
      if (!res.convertedCount) return { main: entries.map(([c, v]) => formatMoneyShort(c, centsToText(v)) + suffix).join(" + "), sub: "" };
      const main = `${res.foreignConverted ? "≈ " : ""}${formatMoneyShort(baseCur, centsToText(res.totalCents))}${suffix}`;
      const sub = res.foreignConverted ? `原币种：${entries.map(([c, v]) => formatMoneyShort(c, centsToText(v)) + suffix).join(" + ")}` : "";
      return { main, sub };
    };
    hero.classList.add("single-col");

    if (col === "hardware") {
      const hws = items.filter((i) => i.annotation?.asset_kind === "hardware");
      const byCur = {};
      const cpdByCur = {};
      let nearest = null;
      for (const it of hws) {
        const amt = it.amount_fact?.value;
        if (amt?.amount_text) {
          byCur[amt.currency] = (byCur[amt.currency] || 0) + amountToCents(amt.amount_text);
          const cpd = costPerDayInfo(it.annotation?.bill_date, amt.currency, amt.amount_text);
          if (cpd) {
            const perDay = Math.max(1, Math.round(amountToCents(amt.amount_text) / cpd.daysUsed));
            cpdByCur[amt.currency] = (cpdByCur[amt.currency] || 0) + perDay;
          }
        }
        const w = warrantyInfo(it.annotation?.bill_date, it.annotation?.warranty_end);
        if (w && w.daysLeft >= 0 && (!nearest || w.daysLeft < nearest.daysLeft)) {
          nearest = { vendor: it.annotation?.vendor || it.display_name, daysLeft: w.daysLeft };
        }
      }
      const tot = fmtNormPair(byCur);
      const cpd = fmtNormPair(cpdByCur, "/天");
      hero.innerHTML = `
        <div class="context-strip">
          <div class="ctx-title-group">
            <div class="ctx-title">硬件与保修</div>
            <div class="ctx-sub">${nearest ? `最近到期：${esc(nearest.vendor)}（还剩 ${nearest.daysLeft} 天）` : "记录购机发票、保修截止日与每日折算成本"}</div>
          </div>
          <div class="ctx-metrics">
            <div class="ctx-metric"><span class="ctx-k">设备数</span><span class="ctx-v">${hws.length} 台</span></div>
            <div class="ctx-metric"><span class="ctx-k">硬件合计（${esc(baseCur)}）</span><span class="ctx-v sensitive">${esc(tot.main)}</span>${tot.sub ? `<span class="ctx-equiv sensitive">${esc(tot.sub)}</span>` : ""}</div>
            <div class="ctx-metric"><span class="ctx-k">合计日均成本</span><span class="ctx-v sensitive">${esc(cpd.main)}</span>${cpd.sub ? `<span class="ctx-equiv sensitive">${esc(cpd.sub)}</span>` : ""}</div>
          </div>
        </div>
      `;
      return;
    }

    if (col === "license") {
      const lics = items.filter((i) => i.annotation?.asset_kind === "license");
      const keyCount = lics.filter((i) => i.annotation?.license_key).length;
      const byCur = {};
      for (const it of lics) {
        const amt = it.amount_fact?.value;
        if (amt?.amount_text) byCur[amt.currency] = (byCur[amt.currency] || 0) + amountToCents(amt.amount_text);
      }
      const tot = fmtNormPair(byCur);
      hero.innerHTML = `
        <div class="context-strip">
          <div class="ctx-title-group">
            <div class="ctx-title">买断软件与密钥</div>
            <div class="ctx-sub">激活密钥单独加密保存在本地，导出表格时自动略过</div>
          </div>
          <div class="ctx-metrics">
            <div class="ctx-metric"><span class="ctx-k">买断软件</span><span class="ctx-v">${lics.length} 款</span></div>
            <div class="ctx-metric"><span class="ctx-k">已存密钥</span><span class="ctx-v">${keyCount} 个</span></div>
            <div class="ctx-metric"><span class="ctx-k">买断合计（${esc(baseCur)}）</span><span class="ctx-v sensitive">${esc(tot.main)}</span>${tot.sub ? `<span class="ctx-equiv sensitive">${esc(tot.sub)}</span>` : ""}</div>
          </div>
        </div>
      `;
      return;
    }

    if (col === "reimbursable") {
      const pend = {};
      const done = {};
      let pendN = 0;
      let doneN = 0;
      for (const it of items) {
        const st = reimbStatusOf(it);
        if (!st) continue;
        const a = it.amount_fact?.value;
        const c = a?.amount_text ? amountToCents(a.amount_text) : 0;
        if (st === "reimbursed") { doneN += 1; if (c) done[a.currency] = (done[a.currency] || 0) + c; }
        else { pendN += 1; if (c) pend[a.currency] = (pend[a.currency] || 0) + c; }
      }
      const pFmt = fmtNormPair(pend);
      const dFmt = fmtNormPair(done);
      hero.innerHTML = `
        <div class="context-strip">
          <div class="ctx-title-group">
            <div class="ctx-title">报销看板</div>
            <div class="ctx-sub">把票据拖到下一列推进进度，也可以点票据右下角的按钮</div>
          </div>
          <div class="ctx-metrics">
            <div class="ctx-metric"><span class="ctx-k">还在路上（${esc(baseCur)}）</span><span class="ctx-v sensitive">${esc(pFmt.main)}</span>${pFmt.sub ? `<span class="ctx-equiv sensitive">${esc(pFmt.sub)}</span>` : ""}</div>
            <div class="ctx-metric"><span class="ctx-k">进行中</span><span class="ctx-v">${pendN} 笔</span></div>
            <div class="ctx-metric"><span class="ctx-k">已到账（${esc(baseCur)}）</span><span class="ctx-v sensitive">${esc(dFmt.main)}</span>${dFmt.sub ? `<span class="ctx-equiv sensitive">${esc(dFmt.sub)}</span>` : ""}</div>
          </div>
        </div>
      `;
      return;
    }

    if (col === "subscription") {
      const subGroups = (state.groups || []).filter((g) => g.kind === "subscription");
      const activeCount = subGroups.filter((g) => g.isActive).length;
      const rec = normalizedRecurringSummary(subGroups, baseCur);
      const mMain = rec.currentMonthlyCents > 0
        ? `${rec.hasForeign ? "≈ " : ""}${formatMoneyShort(baseCur, centsToText(rec.currentMonthlyCents))}`
        : "—";
      const yMain = rec.forward12mCents > 0
        ? `${rec.hasForeign ? "≈ " : ""}${formatMoneyShort(baseCur, centsToText(rec.forward12mCents))}`
        : "—";
      const mRaw = rec.hasForeign && rec.totals.length
        ? rec.totals.map(([cur, m]) => formatMoneyShort(cur, centsToText(m))).join(" + ")
        : "";
      const yRaw = rec.regularMonthlyCents > rec.currentMonthlyCents
        ? `优惠后常态 ≈ ${formatMoneyShort(baseCur, centsToText(rec.regularMonthlyCents))}/月`
        : "";
      hero.innerHTML = `
        <div class="context-strip">
          <div class="ctx-title-group">
            <div class="ctx-title">周期订阅</div>
            <div class="ctx-sub">同一订阅的历史账单自动归集；已停用与已暂停项不计入常态月均</div>
          </div>
          <div class="ctx-metrics">
            <div class="ctx-metric"><span class="ctx-k">在订 / 全部</span><span class="ctx-v">${activeCount} / ${subGroups.length} 项</span></div>
            <div class="ctx-metric"><span class="ctx-k">当期月均（${esc(baseCur)}）</span><span class="ctx-v sensitive">${esc(mMain)}</span>${mRaw ? `<span class="ctx-equiv sensitive">${esc(mRaw)}</span>` : ""}</div>
            <div class="ctx-metric"><span class="ctx-k">未来 12 月预计</span><span class="ctx-v sensitive">${esc(yMain)}</span>${yRaw ? `<span class="ctx-equiv sensitive">${esc(yRaw)}</span>` : ""}</div>
          </div>
        </div>
      `;
      return;
    }

    // CSV view
    const csvs = items.filter((i) => i.status_flags?.is_csv_statement);
    const totalRows = csvs.reduce((s, c) => s + (c.csv_row_count || 0), 0);
    hero.innerHTML = `
      <div class="context-strip">
        <div class="ctx-title-group">
          <div class="ctx-title">CSV 流水明细</div>
          <div class="ctx-sub">可直接在下方筛选支付宝 / 微信流水，挑出订阅或重要消费一键加入账本</div>
        </div>
        <div class="ctx-metrics">
          <div class="ctx-metric"><span class="ctx-k">流水文件</span><span class="ctx-v">${csvs.length} 份</span></div>
          <div class="ctx-metric"><span class="ctx-k">解析明细</span><span class="ctx-v">${totalRows} 条</span></div>
        </div>
      </div>
    `;
  }

  function renderEditorialHero(ws) {
    const hero = $("editorial-hero");
    const items = ws.items || [];
    if (items.length === 0) {
      hero.classList.add("hidden");
      return;
    }
    hero.classList.remove("hidden");

    if (state.collection !== "all") {
      renderFocusedContextStrip(ws, hero);
      return;
    }
    hero.classList.remove("single-col");

    const baseCur = effectiveBaseCurrency(ws);
    const rec = normalizedRecurringSummary(state.groups, baseCur);
    const recorded = (ws.summary_by_currency || []).filter((c) => amountToCents(c.total_recorded) > 0);
    const billCount = recorded.reduce((s, c) => s + (c.bill_count || 0), 0);
    const normRec = sumNormalizedEntries(recorded.map((c) => [c.currency, amountToCents(c.total_recorded)]), baseCur);
    const hasForeign = hasForeignCurrency(ws) || rec.hasForeign || normRec.foreignConverted;
    const corruptedCount = getCorruptedCount(ws);

    // Build proactive Living Signals (integrity_error, trial_expiring, promo_stepup, upcoming_renewal, price_hike, warranty_expiring, reimburse)
    const rawRadar = Array.isArray(ws.asset_radar) ? [...ws.asset_radar] : [];
    if (corruptedCount > 0 && !rawRadar.some((r) => r.kind === "integrity_error")) {
      rawRadar.unshift({
        kind: "integrity_error",
        severity: "danger",
        corrupted_count: corruptedCount,
        label: `发现 ${corruptedCount} 份原件完整性异常`,
        detail: "点击前往「备份与核对」检查缺失或被篡改的原件",
      });
    }

    const signalCards = [];
    const maxSignals = Math.min(3, rawRadar.length);
    for (let idx = 0; idx < maxSignals; idx++) {
      const r = rawRadar[idx];
      if (r.kind === "integrity_error") {
        signalCards.push(`
          <button type="button" class="signal-tile danger" data-sig-nav="security">
            <div class="sig-left">
              <div class="sig-badge-box rose">${ICO.shield}</div>
              <div style="min-width:0">
                <div class="sig-title">${esc(r.label || `发现 ${r.corrupted_count || corruptedCount} 份原件校验异常`)}</div>
                <div class="sig-detail">${esc(r.detail || "请前往「备份与核对」检查原件完整性")}</div>
              </div>
            </div>
            <span style="color:var(--rose)">${ICO.arrowRight}</span>
          </button>
        `);
      } else if (r.kind === "trial_expiring") {
        const badgeCls = r.severity === "danger" || (r.days_left ?? 9) <= 2 ? "rose" : "amber";
        signalCards.push(`
          <button type="button" class="signal-tile" data-sig-idx="${idx}">
            <div class="sig-left">
              <div class="sig-badge-box ${badgeCls}">${ICO.bolt}</div>
              <div style="min-width:0">
                <div class="sig-title">${esc(r.label || `${r.vendor} 试用即将转正`)}</div>
                <div class="sig-detail sensitive">${esc(r.detail || `${r.days_left > 0 ? `${r.days_left} 天后` : "今日"}到期 · 将扣 ${formatMoneyShort(r.currency, r.next_amount_text)}`)}</div>
              </div>
            </div>
            <span style="color:var(--ink-3)">${ICO.arrowRight}</span>
          </button>
        `);
      } else if (r.kind === "promo_stepup") {
        signalCards.push(`
          <button type="button" class="signal-tile" data-sig-idx="${idx}">
            <div class="sig-left">
              <div class="sig-badge-box amber">${ICO.trendUp}</div>
              <div style="min-width:0">
                <div class="sig-title">${esc(r.label || `${r.vendor} 优惠即将恢复原价`)}</div>
                <div class="sig-detail sensitive">${esc(r.detail || `${r.days_left > 0 ? `${r.days_left} 天后` : "今日"}起 ${formatMoneyShort(r.currency, r.current_amount_text)} → ${formatMoneyShort(r.currency, r.next_amount_text)}`)}</div>
              </div>
            </div>
            <span style="color:var(--ink-3)">${ICO.arrowRight}</span>
          </button>
        `);
      } else if (r.kind === "upcoming_renewal") {
        signalCards.push(`
          <button type="button" class="signal-tile" data-sig-idx="${idx}">
            <div class="sig-left">
              <div class="sig-badge-box blue">${ICO.calendar}</div>
              <div style="min-width:0">
                <div class="sig-title">${esc(r.label || `${r.vendor} ${r.auto_renew === false ? "即将到期" : "即将扣费"}`)}</div>
                <div class="sig-detail sensitive">${esc(r.detail || `${r.days_left > 0 ? `${r.days_left} 天后` : "今日"}（${r.next_billing_date || ""}）· ${formatMoneyShort(r.currency, r.amount_text)}`)}</div>
              </div>
            </div>
            <span style="color:var(--ink-3)">${ICO.arrowRight}</span>
          </button>
        `);
      } else if (r.kind === "warranty_expiring") {
        const localDays = localCalendarDaysDiff(r.warranty_end);
        const daysLeft = localDays !== null ? localDays : r.days_left;
        const ring = renderRingGauge(Math.max(8, Math.round((Math.max(0, daysLeft) / 365) * 100)), daysLeft <= 14 ? "var(--rose)" : "var(--iris)", `${Math.max(0, daysLeft)}d`);
        signalCards.push(`
          <button type="button" class="signal-tile" data-sig-idx="${idx}">
            <div class="sig-left">
              ${ring}
              <div style="min-width:0">
                <div class="sig-title">${esc(r.vendor)} 保修提醒</div>
                <div class="sig-detail">${daysLeft > 0 ? `还剩 ${daysLeft} 天` : "今日到期"} · ${esc(r.warranty_end)} 截止</div>
              </div>
            </div>
            <span style="color:var(--ink-3)">${ICO.arrowRight}</span>
          </button>
        `);
      } else if (r.kind === "price_hike") {
        signalCards.push(`
          <button type="button" class="signal-tile" data-sig-idx="${idx}">
            <div class="sig-left">
              <div class="sig-badge-box rose">${ICO.trendUp}</div>
              <div style="min-width:0">
                <div class="sig-title">${esc(r.vendor)} 涨价 +${Math.abs(r.pct_change || 0)}%</div>
                <div class="sig-detail sensitive">${esc(r.detail)}</div>
              </div>
            </div>
            <span style="color:var(--ink-3)">${ICO.arrowRight}</span>
          </button>
        `);
      } else {
        signalCards.push(`
          <button type="button" class="signal-tile" data-sig-idx="${idx}">
            <div class="sig-left">
              <div class="sig-badge-box amber">${ICO.receipt}</div>
              <div style="min-width:0">
                <div class="sig-title sensitive">${esc(r.label)}</div>
                <div class="sig-detail">点击查看并更新报销状态</div>
              </div>
            </div>
            <span style="color:var(--ink-3)">${ICO.arrowRight}</span>
          </button>
        `);
      }
    }

    // 仅当真实 corruptedCount === 0 时才展示“原件均完整”兜底卡
    if (signalCards.length < 2 && corruptedCount === 0) {
      const v = ws.vault;
      signalCards.push(`
        <button type="button" class="signal-tile" data-sig-nav="security">
          <div class="sig-left">
            <div class="sig-badge-box green">${ICO.shield}</div>
            <div>
              <div class="sig-title">${v.source_count} 份原件均完整</div>
              <div class="sig-detail">${v.duplicate_count > 0 ? `已跳过重复 ${v.duplicate_count} 次 · ` : ""}随时可导出备份</div>
            </div>
          </div>
          <span style="color:var(--ink-3)">${ICO.arrowRight}</span>
        </button>
      `);
    }

    const hasRecurring = rec.currentMonthlyCents > 0 || rec.regularMonthlyCents > 0 || rec.forward12mCents > 0;
    const primaryNumHtml = hasRecurring
      ? `<div class="hero-headline-row">
           <div class="hero-big-num sensitive" data-countup="hero-norm-${esc(baseCur)}" data-cur="${esc(baseCur)}" data-cents="${rec.currentMonthlyCents}">${renderEditorialMoney(baseCur, centsToText(rec.currentMonthlyCents), false)}</div>
           <span class="hero-unit">/ 月${hasForeign ? `（折合 ${esc(baseCur)}）` : ""}</span>
         </div>`
      : `<div class="hero-headline-row"><div class="hero-big-num" style="color:var(--ink-3)">—</div><span class="hero-unit">暂无活跃周期订阅</span></div>`;

    const stepUpLineHtml = rec.regularMonthlyCents > rec.currentMonthlyCents
      ? `<div class="hero-stepup-line sensitive">优惠 / 试用结束后常态约 ${esc(formatMoneyShort(baseCur, centsToText(rec.regularMonthlyCents)))} / 月</div>`
      : "";

    const dailyCents = Math.max(1, Math.round(rec.forward12mCents / 365));
    const yearLine = hasRecurring
      ? `未来 12 个月预计 <strong class="sensitive">${esc(formatMoneyShort(baseCur, centsToText(rec.forward12mCents)))}</strong> · 折合每天约 <strong class="sensitive">${esc(formatMoneyShort(baseCur, centsToText(dailyCents)))}</strong>`
      : "记一笔周期订阅后，这里会自动展示月均与未来 12 个月预计支出";

    const recordedLine = normRec.convertedCount > 0
      ? `已录金额 ${billCount} 笔（共 ${items.length} 份原件），历史录入合计 <span class="sensitive">${normRec.foreignConverted ? "≈ " : ""}${esc(formatMoneyShort(baseCur, centsToText(normRec.totalCents)))}</span>`
      : `共 ${items.length} 份原件`;

    const topRightPill = hasForeign
      ? `<button type="button" class="hero-norm-pill ${state.heroFxOpen ? "active" : ""}" data-toggle-hero-fx aria-expanded="${state.heroFxOpen ? "true" : "false"}">${ICO.fx} 折合 ${esc(baseCur)} · 参考汇率 ▾</button>`
      : `<button type="button" class="hero-norm-pill" data-open-fx title="切换主统计币种或查看离线汇率">${ICO.fx} 主币种 ${esc(baseCur)}</button>`;

    let breakdownHtml = "";
    if (hasForeign && state.heroFxOpen) {
      const subChips = rec.totals.map(([cur, m, y]) =>
        `<span class="hero-fx-chip sensitive">${esc(formatMoneyShort(cur, centsToText(m)))}/月<small>${esc(cur)} · 年 ${esc(formatMoneyShort(cur, centsToText(y)))}</small></span>`
      ).join("");
      const recChips = recorded.map((c) =>
        `<span class="hero-fx-chip sensitive">${esc(formatMoneyShort(c.currency, c.total_recorded))}<small>${esc(c.currency)} 历史已录</small></span>`
      ).join("");
      const skipNote = rec.skippedCurs.length ? `（未含暂不支持换算的 ${rec.skippedCurs.join(" / ")}）` : "";
      breakdownHtml = `
        <div class="hero-fx-breakdown">
          <div class="hero-fx-breakdown-head">
            <span>${esc(fxDisclosureCopy())}${esc(skipNote)}</span>
            <button type="button" class="fx-rate-btn" data-open-fx>${ICO.fx} 调整主币种 / 汇率</button>
          </div>
          ${subChips ? `<div class="hero-fx-breakdown-chips">${subChips}</div>` : ""}
          ${!subChips && recChips ? `<div class="hero-fx-breakdown-chips">${recChips}</div>` : ""}
        </div>
      `;
    }

    hero.innerHTML = `
      <div class="hero-primary">
        <div class="hero-top-bar">
          <span class="hero-eyebrow">订阅月均支出</span>
          ${topRightPill}
        </div>

        <div>
          ${primaryNumHtml}
          ${stepUpLineHtml}
        </div>

        ${breakdownHtml}

        <div class="hero-foot">
          <div class="hero-year">${yearLine}</div>
          <div class="hero-recorded">${recordedLine}</div>
        </div>
      </div>

      <div class="hero-signals">${signalCards.join("")}</div>
    `;

    runCountUps(hero);
    assignStagger(hero);
    bindFxQuickControls(hero);
    hero.querySelector("[data-toggle-hero-fx]")?.addEventListener("click", () => {
      state.heroFxOpen = !state.heroFxOpen;
      renderEditorialHero(ws);
    });

    hero.querySelectorAll("[data-sig-idx]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const r = rawRadar[Number(btn.getAttribute("data-sig-idx"))];
        if (!r) return;
        if (r.kind === "integrity_error") {
          navigateTo("security");
          return;
        }
        if (r.source_id) {
          const found = items.find((i) => i.source_id === r.source_id);
          if (found) { openDrawer(found); return; }
        }
        if (r.subscription_id) {
          const sub = state.subscriptionsById.get(r.subscription_id);
          const sid = sub?.latest_source_id || sub?.linked_source_ids?.[0];
          const found = sid ? items.find((i) => i.source_id === sid) : null;
          if (found) { openDrawer(found); return; }
        }
        state.collection = "reimbursable";
        renderAssetsPane(ws);
      });
    });
    hero.querySelectorAll("[data-sig-nav]").forEach((btn) => {
      btn.addEventListener("click", () => navigateTo(btn.getAttribute("data-sig-nav")));
    });
  }

  function renderAssetCard(item, isWide) {
    const ann = item.annotation || {};
    const amtVal = item.amount_fact ? item.amount_fact.value : null;
    const perVal = item.period_fact ? item.period_fact.value : null;
    const flags = item.status_flags || {};
    const kind = ann.asset_kind || "general";
    const kindMeta = ASSET_KIND_META[kind] || ASSET_KIND_META.general;
    const group = kind === "subscription" ? groupOfItem(item.source_id) : null;
    const sub = group?.sub || subscriptionOfItem(item);
    const title = sub?.vendor || ann.vendor || item.display_name;
    const subLine = sub?.plan_name || ann.plan_name || (ann.vendor ? item.display_name : item.media_type);
    const brand = brandStyleFor(title);
    const drift = item.price_drift || null;
    const prog = kind === "subscription" ? periodProgressInfo(perVal) : null;
    const renewal = group?.renewal || (kind === "subscription" ? nextRenewalInfo(item, sub) : null);
    const isInactiveSub = Boolean(sub && (sub.lifecycle_status === "cancelled" || sub.lifecycle_status === "paused"));

    let driftPill = "";
    if (drift) {
      const up = drift.direction === "up";
      driftPill = `<span class="micro-pill ${up ? "rose" : "green"}" title="较上期 ${esc(drift.prev_text)} 变动 ${esc(drift.diff_text)}">${up ? ICO.trendUp : ICO.trendDown} ${up ? `+${Math.abs(drift.pct_change)}%` : `-${Math.abs(drift.pct_change)}%`}</span>`;
    }

    let priceHtml = "";
    const targetCur = effectiveBaseCurrency(state.workspace);
    const curPhAmt = sub?.current_phase?.amount_text;
    const hasCurPhAmt = curPhAmt != null && String(curPhAmt).trim() !== "";
    const dispAmt = kind === "subscription" && hasCurPhAmt
      ? { currency: sub.current_phase.currency || sub.upcoming_currency || amtVal?.currency || "CNY", amount_text: String(curPhAmt) }
      : (kind === "subscription" && sub?.upcoming_amount_text && sub?.upcoming_currency)
        ? { currency: sub.upcoming_currency, amount_text: sub.upcoming_amount_text }
        : amtVal;

    if (dispAmt && dispAmt.amount_text != null && String(dispAmt.amount_text).trim() !== "") {
      const cyc = kind === "hardware"
        ? "一次购入"
        : kind === "license"
          ? "终身买断"
          : formatCycleLabel(sub?.billing_cycle || ann.billing_cycle, sub?.cadence_unit, sub?.cadence_count);
      const equiv = amountToCents(dispAmt.amount_text) > 0
        ? formatNormalizedEquiv(dispAmt.currency, dispAmt.amount_text, targetCur)
        : "";
      priceHtml = `
        <div class="oc-price-cluster">
          <div class="oc-amount sensitive">${renderEditorialMoney(dispAmt.currency, dispAmt.amount_text, !CURRENCY_SYMBOLS[dispAmt.currency])}</div>
          ${equiv ? `<span class="oc-equiv sensitive num" title="按本地参考汇率折算，原币种不变">${esc(equiv)}</span>` : ""}
          ${driftPill}
        </div>
        <span class="oc-cycle">${esc(cyc)}</span>
      `;
    } else if (flags.is_csv_statement) {
      priceHtml = `<span class="micro-pill slate">CSV 流水 · ${item.csv_row_count} 条</span><span class="oc-cycle">点击查看</span>`;
    } else if (flags.is_credit_or_order_warning) {
      priceHtml = `<span class="micro-pill amber">退款 / 未付订单</span><span class="oc-cycle">未计入</span>`;
    } else {
      priceHtml = `<span style="font-size:13px;font-weight:700;color:var(--amber)">缺少金额</span><span class="oc-cycle">点击补充</span>`;
    }

    let bodyHtml = "";
    if (kind === "hardware") {
      const w = warrantyInfo(ann.bill_date, ann.warranty_end);
      const cpd = amtVal ? costPerDayInfo(ann.bill_date, amtVal.currency, amtVal.amount_text) : null;
      const extraMeta = isWide
        ? `<div style="display:flex;gap:14px;flex-wrap:wrap;font-size:12px;color:var(--ink-3)">${ann.bill_date ? `<span>购入 ${esc(ann.bill_date)}</span>` : ""}${ann.warranty_end ? `<span>保修至 ${esc(ann.warranty_end)}</span>` : ""}${ann.notes ? `<span>${esc(ann.notes)}</span>` : ""}</div>`
        : "";
      if (w || cpd) {
        bodyHtml = `
          <div class="hw-instrument">
            <div>
              ${cpd ? `<div class="hw-cpd-num sensitive">${esc(cpd.perDayText)} <span style="font-size:11.5px;font-weight:500;color:var(--ink-3)">/ 天</span></div><div class="hw-cpd-sub">已用 ${cpd.daysUsed} 天${w ? ` · ${esc(w.statusLabel)}` : ""}</div>` : `<div class="hw-cpd-sub">${esc(w.statusLabel)}</div>`}
            </div>
            ${w ? renderRingGauge(w.remPct, w.color, w.shortTag) : ""}
          </div>
          ${extraMeta}
        `;
      } else {
        bodyHtml = extraMeta;
      }
    } else if (kind === "license") {
      const parts = [];
      if (ann.license_scope) parts.push(`<div style="font-size:12px;color:var(--ink-2)">${esc(ann.license_scope)}${isWide && ann.bill_date ? ` · 购于 ${esc(ann.bill_date)}` : ""}</div>`);
      if (ann.license_key) {
        parts.push(`
          <div class="serial-plate">
            <span class="sensitive">${esc(maskLicenseKey(ann.license_key))}</span>
            <button type="button" class="copy-key-pill" data-copy-key-sid="${esc(item.source_id)}">${ICO.copy} 复制密钥</button>
          </div>
        `);
      }
      if (isWide && ann.notes) parts.push(`<div style="font-size:12px;color:var(--ink-3)">${esc(ann.notes)}</div>`);
      bodyHtml = parts.join("");
    } else if (kind === "subscription") {
      const subBadges = [];
      if (sub) {
        const st = sub.lifecycle_status || "active";
        if (st !== "active" && LIFECYCLE_META[st]) {
          const stTxt = st === "cancel_at_period_end" && sub.cancel_effective_date
            ? `已取消 · 可用至 ${sub.cancel_effective_date.slice(5).replace("-", "/")}`
            : LIFECYCLE_META[st].label;
          subBadges.push(`<span class="micro-pill ${LIFECYCLE_META[st].pill}">${esc(stTxt)}</span>`);
        }
        if (sub.auto_renew === false && st === "active") {
          subBadges.push(`<span class="micro-pill slate">到期不续</span>`);
        }
        const curPh = sub.current_phase;
        const nxtPh = sub.next_phase;
        if (curPh && (curPh.phase_kind === "promo" || curPh.phase_kind === "trial") && nxtPh && !isInactiveSub) {
          const trans = sub.phase_transition_date ? sub.phase_transition_date.slice(5).replace("-", "/") : "";
          const remPart = curPh.remaining_cycles != null && curPh.remaining_cycles > 0
            ? (curPh.phase_kind === "trial" ? `试用中` : `优惠剩 ${curPh.remaining_cycles} 期`)
            : (curPh.phase_kind === "trial" ? "试用中" : "优惠期");
          const nxtTxt = formatMoneyShort(nxtPh.currency || curPh.currency, nxtPh.amount_text);
          const verb = curPh.phase_kind === "trial" ? "转正" : "涨至";
          subBadges.push(`<span class="micro-pill amber sensitive">${esc(remPart)}${trans ? ` · ${esc(trans)}` : ""} ${verb} ${esc(nxtTxt)}</span>`);
        }
        if (typeof sub.personal_share_ratio === "number" && sub.personal_share_ratio > 0 && sub.personal_share_ratio < 0.999) {
          subBadges.push(`<span class="micro-pill iris">个人分摊 ${Math.round(sub.personal_share_ratio * 100)}%</span>`);
        }
      }

      let meterHtml = "";
      if (renewal?.inactive) {
        const stLbl = LIFECYCLE_META[renewal.status]?.label || "已停用";
        meterHtml = `<div class="meter-caption"><span>${esc(stLbl)}${renewal.cancelDate ? ` · 截至 ${esc(renewal.cancelDate)}` : ""}</span><span>不计入月均</span></div>`;
      } else if (renewal && !renewal.stale) {
        const lead = renewal.status === "cancel_at_period_end"
          ? `可用至 ${renewal.date.slice(5).replace("-", "/")}`
          : renewal.autoRenew === false
            ? `本期至 ${renewal.date.slice(5).replace("-", "/")}`
            : `下次扣费 · ${renewal.date.slice(5).replace("-", "/")}`;
        meterHtml = `
          <div>
            <div class="meter-caption"><span>${esc(lead)}</span><span>${esc(relDayLabel(renewal.daysLeft))}</span></div>
            ${renderTickMeter(renewal.pct, renewal.status === "cancel_at_period_end")}
          </div>
        `;
      } else if (renewal?.stale) {
        meterHtml = `
          <div>
            <div class="meter-caption"><span>最近账单期至 ${esc(renewal.last)}</span><span>未录新账单（待核实）</span></div>
            ${renderTickMeter(100, true)}
          </div>
        `;
      } else if (prog) {
        meterHtml = `
          <div>
            <div class="meter-caption"><span>${esc(prog.range)}</span><span>${esc(prog.statusLabel)}</span></div>
            ${renderTickMeter(prog.pct, prog.periodEnded)}
          </div>
        `;
      } else if (ann.bill_date) {
        meterHtml = `<div style="font-size:12px;color:var(--ink-3)">账单日 ${esc(ann.bill_date)}</div>`;
      }
      const noteText = String(sub?.notes || ann.notes || "").trim();
      bodyHtml = `
        ${subBadges.length ? `<div class="oc-badges-row">${subBadges.join("")}</div>` : ""}
        ${meterHtml}
        ${noteText ? `<div class="oc-note" title="${esc(noteText)}">${esc(noteText)}</div>` : ""}
      `;
    } else if (kind === "reimbursable") {
      bodyHtml = `
        ${ann.bill_date ? `<div style="font-size:12px;color:var(--ink-3)">开票日期 ${esc(ann.bill_date)}${ann.notes ? ` · ${esc(ann.notes.slice(0, 26))}` : ""}</div>` : ""}
        <div class="ticket-divider"></div>
      `;
    } else if (ann.bill_date) {
      bodyHtml = `<div style="font-size:12px;color:var(--ink-3)">日期 ${esc(ann.bill_date)}</div>`;
    }

    const reimbStatus = ann.reimburse_status && ann.reimburse_status !== "none"
      ? ann.reimburse_status
      : kind === "reimbursable" ? "pending" : null;
    const stampHtml = reimbStatus && REIMBURSE_META[reimbStatus]
      ? `<button type="button" class="stamp-btn ${REIMBURSE_META[reimbStatus].cls}" data-reimb-sid="${esc(item.source_id)}" data-reimb-cur="${esc(reimbStatus)}" title="点击切换报销进度">${REIMBURSE_META[reimbStatus].label} ${ICO.refresh}</button>`
      : "";

    const metaStr = [sub?.account_label || ann.account_label, sub?.category || ann.category, flags.has_duplicate ? `防重 ×${item.occurrence_count}` : ""].filter(Boolean).join(" · ") || "未分组";
    const spineHtml = kind === "subscription" ? `<span class="obj-spine" style="background:${brand.bg}"></span>` : "";
    const hasConflict = getConflictFlags(item).hasAnyConflict;
    const showKindPill = hasConflict || state.collection === "all";
    const kindPillHtml = showKindPill
      ? `<span class="micro-pill ${hasConflict ? "amber" : kindMeta.pill}">${hasConflict ? "待确认冲突" : esc(kindMeta.label)}</span>`
      : "";
    const integrityHtml = item.object_intact === false ? `<span class="micro-pill rose" title="原件校验异常">校验异常</span>` : "";
    const billCountHtml = group && group.items.length > 1 ? `<span class="bill-count" title="同一个订阅的账单，点开卡片可以逐张查看">${group.items.length} 张账单</span>` : "";

    return `
      <article class="obj-card kind-${esc(kind)} ${isInactiveSub ? "is-inactive" : ""}" tabindex="0" role="button" data-source-id="${esc(item.source_id)}">
        ${spineHtml}
        <div class="oc-top">
          <div class="oc-id">
            <div class="brand-badge" style="background:${brand.bg}">${esc(brand.mark)}</div>
            <div style="min-width:0">
              <div class="oc-title">${esc(title)}</div>
              <div class="oc-sub">${esc(subLine)}</div>
            </div>
          </div>
          ${kindPillHtml}
        </div>

        <div class="oc-price-row">${priceHtml}</div>
        ${bodyHtml}

        <div class="oc-foot ${kind === "reimbursable" ? "" : "ruled"}">
          <span class="sensitive" style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap">${esc(metaStr)}</span>
          <span class="oc-foot-right">${billCountHtml}${stampHtml || integrityHtml}</span>
        </div>
      </article>
    `;
  }

  function renderFilingStripRow(item) {
    const ann = item.annotation || {};
    const amtVal = item.amount_fact ? item.amount_fact.value : null;
    const perVal = item.period_fact ? item.period_fact.value : null;
    const flags = item.status_flags || {};
    const title = ann.vendor || item.display_name;
    const brand = brandStyleFor(title);

    const targetCur = effectiveFxTarget(state.workspace);
    const conflicts = getConflictFlags(item);
    const reasonText = describeExtractionReason(item);
    let meta = "";
    let rightHtml = "";
    if (flags.is_csv_statement) {
      meta = `${item.display_name} · ${item.csv_row_count || 0} 条流水${ann.account_label ? ` · ${ann.account_label}` : ""}`;
      rightHtml = `<span class="micro-pill slate">CSV 流水</span><button type="button" class="btn btn-soft btn-sm" data-open-csv-view="1">查看流水</button>`;
    } else if (flags.needs_manual_entry || conflicts.hasAnyConflict) {
      const conflictHint = conflicts.hasPeriodConflict && !conflicts.hasAmountConflict
        ? "检测到多个候选服务周期待确认"
        : conflicts.hasAmountConflict ? "检测到多个候选金额待确认" : "尚未记录金额";
      meta = `${item.media_type} · ${formatBytes(item.byte_length)} · ${reasonText || conflictHint}`;
      rightHtml = `<span class="micro-pill amber">${conflicts.hasAnyConflict ? "待确认" : "缺少金额"}</span><button type="button" class="btn btn-soft btn-sm" data-open-triage="1">去补充</button>`;
    } else {
      const range = perVal?.period_start ? `${perVal.period_start} — ${perVal.period_end}` : ann.bill_date || "";
      meta = [ann.plan_name, range, ann.account_label].filter(Boolean).join(" · ");
      const driftBadge = item.price_drift
        ? `<span class="micro-pill ${item.price_drift.direction === "up" ? "rose" : "green"}">${item.price_drift.direction === "up" ? `+${Math.abs(item.price_drift.pct_change)}%` : `-${Math.abs(item.price_drift.pct_change)}%`}</span>`
        : "";
      const equiv = amtVal?.amount_text ? formatNormalizedEquiv(amtVal.currency, amtVal.amount_text, targetCur) : "";
      rightHtml = `${driftBadge}${amtVal?.amount_text ? `<strong class="sensitive num" style="font-size:13.5px">${esc(formatMoney(amtVal.currency, amtVal.amount_text))}</strong>` : ""}${equiv ? `<span class="oc-equiv sensitive num">${esc(equiv)}</span>` : ""}<span class="micro-pill slate">往期</span>`;
    }

    return `
      <div class="filing-strip" tabindex="0" role="button" data-source-id="${esc(item.source_id)}">
        <div class="filing-left">
          <div class="brand-badge brand-badge-sm" style="background:${brand.bg}">${esc(brand.mark)}</div>
          <div style="min-width:0">
            <div class="filing-title">${esc(title)}</div>
            <div class="filing-meta sensitive">${esc(meta)}</div>
          </div>
        </div>
        <div class="filing-right">${rightHtml}</div>
      </div>
    `;
  }

  function renderObjectGallery(list, stage) {
    const isWide = state.collection === "hardware" || state.collection === "license";
    // 同一个订阅的多张账单只显示最新一张；搜到旧账单时也换成它所属订阅的最新卡片
    const seen = new Set();
    list = list.map((it) => {
      const g = it.annotation?.asset_kind === "subscription" ? groupOfItem(it.source_id) : null;
      return g ? g.latest : it;
    }).filter((it) => (seen.has(it.source_id) ? false : seen.add(it.source_id)));
    if (state.sortOrder === "renewal_asc") {
      list.sort((a, b) => renewalSortScore(a) - renewalSortScore(b));
    } else if (state.sortOrder === "amount_desc") {
      const targetCur = effectiveBaseCurrency(state.workspace);
      const sortVal = (it) => {
        const v = it.amount_fact?.value;
        if (!v?.amount_text) return -1;
        const c = amountToCents(v.amount_text);
        const nc = convertCents(c, v.currency, targetCur);
        return nc !== null ? nc : c;
      };
      list.sort((a, b) => sortVal(b) - sortVal(a));
    } else if (state.sortOrder === "date_desc") {
      list.sort(compareItemsNewestFirst);
    }
    let mainItems = list;
    let secondaryItems = [];
    let secondaryLabel = "";

    if (state.collection === "all") {
      mainItems = [];
      secondaryItems = [];
      for (const it of list) {
        const f = it.status_flags || {};
        if (f.is_csv_statement || f.needs_manual_entry || isActiveCreditWarning(it)) {
          secondaryItems.push(it);
        } else {
          mainItems.push(it);
        }
      }
      secondaryLabel = "流水与待处理文件";
    }

    const gridClass = isWide
      ? (mainItems.length === 1 ? "wide-grid solo-grid" : "wide-grid")
      : "";
    const primaryHtml = mainItems.length
      ? `<div class="object-gallery ${gridClass}">${mainItems.map((it) => renderAssetCard(it, isWide)).join("")}</div>`
      : "";

    if (secondaryItems.length === 0) {
      state.secondaryBatchMode = false;
      state.secondarySelectedIds.clear();
      state.secondaryBatchConfirm = false;
      state.secondaryLastCheckedIdx = -1;
    } else if (state.secondaryBatchMode) {
      const validSec = new Set(secondaryItems.map((i) => i.source_id));
      for (const id of [...state.secondarySelectedIds]) {
        if (!validSec.has(id)) state.secondarySelectedIds.delete(id);
      }
      if (state.secondarySelectedIds.size === 0) state.secondaryBatchConfirm = false;
    }

    const renderSecondaryBatchRow = (item, idx) => {
      const ann = item.annotation || {};
      const flags = item.status_flags || {};
      const conflicts = getConflictFlags(item);
      const title = ann.vendor || item.display_name;
      const brand = brandStyleFor(title);
      const reasonText = describeExtractionReason(item);
      let meta = "";
      let badgeHtml = "";
      if (flags.is_csv_statement) {
        meta = `${item.display_name} · ${item.csv_row_count || 0} 条流水`;
        badgeHtml = `<span class="micro-pill slate">CSV 流水</span>`;
      } else if (isActiveCreditWarning(item)) {
        meta = `${item.display_name} · ${formatBytes(item.byte_length)}`;
        badgeHtml = `<span class="micro-pill amber">退款 / 未付</span>`;
      } else {
        meta = `${item.display_name} · ${formatBytes(item.byte_length)}${reasonText ? ` · ${reasonText}` : ""}`;
        badgeHtml = `<span class="micro-pill amber">${conflicts.hasAnyConflict ? "待确认" : "缺少金额"}</span>`;
      }
      const checked = state.secondarySelectedIds.has(item.source_id);
      return `
        <div class="filing-strip ${checked ? "batch-selected" : ""}" data-sec-batch-sid="${esc(item.source_id)}" data-sec-batch-idx="${idx}" role="checkbox" aria-checked="${checked ? "true" : "false"}" tabindex="0">
          <div class="filing-left">
            <input type="checkbox" class="batch-check" data-sec-chk="${esc(item.source_id)}" ${checked ? "checked" : ""} aria-label="选择 ${esc(title)}">
            <div class="brand-badge brand-badge-sm" style="background:${brand.bg}">${esc(brand.mark)}</div>
            <div style="min-width:0">
              <div class="filing-title">${esc(title)}</div>
              <div class="filing-meta sensitive">${esc(meta)}</div>
            </div>
          </div>
          <div class="filing-right">
            ${badgeHtml}
            <button type="button" class="btn btn-ghost btn-xs" data-sec-preview-sid="${esc(item.source_id)}">查看</button>
          </div>
        </div>
      `;
    };

    const secSelCount = state.secondarySelectedIds.size;
    const secNonBill = secondaryItems.filter((it) => it.non_bill_likely);
    const secAllSelected = secondaryItems.length > 0 && secSelCount === secondaryItems.length;
    const secondaryHeadActions = state.secondaryBatchMode
      ? `
        <div class="stage-batch-bar">
          <span style="font-size:12px;color:var(--ink-3)">已选 <strong>${secSelCount}</strong> / ${secondaryItems.length} 项</span>
          ${secNonBill.length > 0 ? `<button type="button" id="btn-sec-sel-nonbill" class="btn btn-soft btn-xs">勾选疑似非账单 (${secNonBill.length})</button>` : ""}
          <button type="button" id="btn-sec-toggle-all" class="btn btn-ghost btn-xs">${secAllSelected ? "取消全选" : "全选"}</button>
          <button type="button" id="btn-sec-ask-delete" class="btn btn-rose btn-xs" ${secSelCount === 0 ? "disabled" : ""}>删除已选 (${secSelCount})</button>
          <button type="button" id="btn-sec-exit-batch" class="btn btn-soft btn-xs">完成</button>
        </div>
      `
      : `<button type="button" id="btn-sec-enter-batch" class="btn btn-ghost btn-xs">批量清理</button>`;

    const secondaryConfirmHtml = state.secondaryBatchMode && state.secondaryBatchConfirm && secSelCount > 0
      ? `
        <div class="delete-confirm stage-batch-confirm">
          <span>确定永久删除已选的 ${secSelCount} 份记录和对应的加密原件吗？此操作不可撤销。</span>
          <div class="btn-row">
            <button type="button" id="btn-sec-cancel-delete" class="btn btn-ghost btn-sm">取消</button>
            <button type="button" id="btn-sec-confirm-delete" class="btn btn-rose btn-sm">确认删除 ${secSelCount} 份</button>
          </div>
        </div>
      `
      : "";

    const secondaryHtml = secondaryItems.length
      ? `
        <div class="stage-section" ${mainItems.length === 0 ? 'style="margin-top:0"' : ""}>
          <div class="stage-section-head">
            <span class="stage-section-title">${esc(secondaryLabel)} <span class="micro-pill slate">${secondaryItems.length}</span></span>
            ${secondaryHeadActions}
          </div>
          ${secondaryConfirmHtml}
          <div class="filing-list">${state.secondaryBatchMode ? secondaryItems.map(renderSecondaryBatchRow).join("") : secondaryItems.map(renderFilingStripRow).join("")}</div>
        </div>
      `
      : "";

    stage.innerHTML = `${primaryHtml}${secondaryHtml}`;
    bindStageActions(stage);

    if (secondaryItems.length > 0) {
      $("btn-sec-enter-batch")?.addEventListener("click", () => {
        state.secondaryBatchMode = true;
        state.secondarySelectedIds.clear();
        state.secondaryBatchConfirm = false;
        state.secondaryLastCheckedIdx = -1;
        renderAssetsPane(state.workspace);
      });
      $("btn-sec-exit-batch")?.addEventListener("click", () => {
        state.secondaryBatchMode = false;
        state.secondarySelectedIds.clear();
        state.secondaryBatchConfirm = false;
        state.secondaryLastCheckedIdx = -1;
        renderAssetsPane(state.workspace);
      });
      $("btn-sec-sel-nonbill")?.addEventListener("click", () => {
        secNonBill.forEach((it) => state.secondarySelectedIds.add(it.source_id));
        state.secondaryBatchConfirm = false;
        renderAssetsPane(state.workspace);
      });
      $("btn-sec-toggle-all")?.addEventListener("click", () => {
        if (secAllSelected) {
          state.secondarySelectedIds.clear();
        } else {
          secondaryItems.forEach((it) => state.secondarySelectedIds.add(it.source_id));
        }
        state.secondaryBatchConfirm = false;
        renderAssetsPane(state.workspace);
      });
      $("btn-sec-ask-delete")?.addEventListener("click", () => {
        if (state.secondarySelectedIds.size === 0) return;
        state.secondaryBatchConfirm = true;
        renderAssetsPane(state.workspace);
      });
      $("btn-sec-cancel-delete")?.addEventListener("click", () => {
        state.secondaryBatchConfirm = false;
        renderAssetsPane(state.workspace);
      });
      $("btn-sec-confirm-delete")?.addEventListener("click", async () => {
        const ids = [...state.secondarySelectedIds];
        if (!ids.length) return;
        const btn = $("btn-sec-confirm-delete");
        btn.disabled = true; btn.textContent = "删除中…";
        try {
          await deleteSourcesBatch(ids);
        } catch (err) {
          showToast(err.message || "批量删除失败", "error");
          btn.disabled = false; btn.textContent = `确认删除 ${ids.length} 份`;
        }
      });
      if (state.secondaryBatchMode) {
        const toggleSecRow = (sid, idx, shiftKey) => {
          const wantChecked = !state.secondarySelectedIds.has(sid);
          if (shiftKey && state.secondaryLastCheckedIdx >= 0 && state.secondaryLastCheckedIdx < secondaryItems.length) {
            const [lo, hi] = [Math.min(state.secondaryLastCheckedIdx, idx), Math.max(state.secondaryLastCheckedIdx, idx)];
            for (let k = lo; k <= hi; k += 1) {
              if (wantChecked) state.secondarySelectedIds.add(secondaryItems[k].source_id);
              else state.secondarySelectedIds.delete(secondaryItems[k].source_id);
            }
          } else {
            if (wantChecked) state.secondarySelectedIds.add(sid);
            else state.secondarySelectedIds.delete(sid);
          }
          state.secondaryLastCheckedIdx = idx;
          state.secondaryBatchConfirm = false;
          renderAssetsPane(state.workspace);
        };
        stage.querySelectorAll("[data-sec-preview-sid]").forEach((btn) => {
          btn.addEventListener("click", (e) => {
            e.stopPropagation();
            const found = (state.workspace.items || []).find((i) => i.source_id === btn.getAttribute("data-sec-preview-sid"));
            if (found) openDrawer(found);
          });
        });
        stage.querySelectorAll("[data-sec-batch-sid]").forEach((row) => {
          const sid = row.getAttribute("data-sec-batch-sid");
          const idx = Number(row.getAttribute("data-sec-batch-idx"));
          row.addEventListener("click", (e) => {
            if (e.target.closest("[data-sec-preview-sid]")) return;
            toggleSecRow(sid, idx, e.shiftKey);
          });
          row.addEventListener("keydown", (e) => {
            if ((e.key === " " || e.key === "Enter") && e.target === row) {
              e.preventDefault();
              toggleSecRow(sid, idx, e.shiftKey);
            }
          });
        });
      }
    }
  }

  function csvRowDirectionMeta(r) {
    const dir = String(r?.direction || "").trim().toLowerCase();
    const st = String(r?.status || "").trim().toLowerCase();
    const looksClosed = ["closed", "failed", "cancelled", "canceled", "void"].includes(dir)
      || (dir === "refund" && /关闭|失败|取消|作废|closed|failed|cancel|void/.test(st));
    if (looksClosed) return { nonExpense: true, label: "交易关闭", pill: "slate" };
    if (dir === "refund") return { nonExpense: true, label: "退款", pill: "amber" };
    if (dir === "income") return { nonExpense: true, label: "收入", pill: "green" };
    if (dir === "neutral") return { nonExpense: true, label: "中性交易", pill: "slate" };
    return { nonExpense: false, label: "", pill: "slate" };
  }

  function extractCsvProvenance(it) {
    if (it?.csv_provenance && it.csv_provenance.parent_source_id) {
      return {
        parent_source_id: String(it.csv_provenance.parent_source_id),
        row_number: it.csv_provenance.row_number != null ? Number(it.csv_provenance.row_number) : null,
      };
    }
    const notes = String(it?.annotation?.notes || "");
    const m = notes.match(/源自\s*CSV\s*流水第\s*(\d+)\s*行[（(]([^）)]+)[）)]/);
    if (m) return { parent_source_id: m[2].trim(), row_number: Number(m[1]) };
    return null;
  }

  function findCsvMatch(r, allVaultItems, parentSourceId, fallbackCurrency) {
    const rowNo = r.row_number != null ? Number(r.row_number) : null;
    if (parentSourceId && rowNo !== null) {
      const exact = (allVaultItems || []).find((it) => {
        if (it.status_flags?.is_csv_statement) return false;
        const prov = extractCsvProvenance(it);
        return prov && prov.parent_source_id === parentSourceId && prov.row_number === rowNo;
      });
      if (exact) return { kind: "exact", item: exact };
    }
    const rDate = String(r.date || "").slice(0, 10);
    const rMerch = String(r.merchant || "").trim().toLowerCase();
    const rAmt = String(r.amount_text || "").trim();
    const rCur = String(r.currency || fallbackCurrency || "").trim().toUpperCase();
    if (!rMerch || !rDate || !rAmt || !rCur) return null;
    const fuzzy = (allVaultItems || []).find((it) => {
      if (it.status_flags?.is_csv_statement) return false;
      const a = it.annotation || {};
      const v = it.amount_fact?.value;
      if (!v || v.currency !== rCur || v.amount_text !== rAmt) return false;
      const sameVendor = (a.vendor || "").trim().toLowerCase() === rMerch;
      const sameDate = (a.bill_date || "").slice(0, 10) === rDate;
      return sameVendor && sameDate;
    });
    return fuzzy ? { kind: "fuzzy", item: fuzzy } : null;
  }

  function formatCsvAmountHtml(r, fallbackCur) {
    const rawCur = String(r.currency || "").trim().toUpperCase();
    const amt = String(r.amount_text || "").trim();
    if (!amt) return "—";
    if (rawCur) return esc(formatMoney(rawCur, amt));
    if (fallbackCur) {
      return `${esc(formatMoney(fallbackCur, amt))}<span class="csv-unmarked" title="原流水未标注币种，按所选默认币种展示与加入">默认</span>`;
    }
    const [whole, frac] = amt.split(".");
    const numStr = `${formatWithCommas(whole || "0")}${frac !== undefined ? `.${frac}` : ""}`;
    return `${esc(numStr)}<span class="csv-unmarked">未标注币种</span>`;
  }

  function csvTruncationText(item, rowCount) {
    const meta = item?.extraction_meta || {};
    if (!meta.truncated) return "";
    const total = meta.total_rows || meta.total_count;
    return total
      ? `提示：原流水文件共 ${total} 条记录，当前已展示前 ${rowCount} 条，其余记录未在表格展开（原件已完整存证）。`
      : `提示：原流水文件行数超过单次展示上限，当前已展示前 ${rowCount} 条（原件已完整存证）。`;
  }

  function renderCsvCurrencyOptionsHtml(selectedVal) {
    const curs = state.bootstrap?.currencies || FX_CURRENCIES;
    return `<option value="" ${!selectedVal ? "selected" : ""}>默认币种：未选择</option>` +
      curs.map((c) => `<option value="${esc(c)}" ${selectedVal === c ? "selected" : ""}>默认：${esc(c)} ${esc(CURRENCY_SYMBOLS[c] || "")}</option>`).join("");
  }

  function renderCsvWorkspace(list, stage) {
    const cardsHtml = list.map((item, cIdx) => {
      const ann = item.annotation || {};
      const title = ann.vendor || item.display_name;
      const brand = brandStyleFor(title);
      const rows = (item.candidates || [])
        .filter((c) => c.kind === "csv_transaction")
        .map((c) => ({ ...c.value, raw_line: c.excerpt }));
      const hasUnmarked = rows.some((r) => !String(r.currency || "").trim());
      const truncMsg = csvTruncationText(item, rows.length);
      const prevUi = state.csvUiState.get(item.source_id);
      const defCur = prevUi?.defaultCurrency || "";

      return `
        <section class="csv-ws-card" data-csv-card="${cIdx}" data-csv-sid="${esc(item.source_id)}">
          <div class="csv-ws-head">
            <div class="csv-ws-id">
              <div class="brand-badge brand-badge-sm" style="background:${brand.bg}">${esc(brand.mark)}</div>
              <div style="min-width:0">
                <div style="font-size:14.5px;font-weight:700">${esc(title)}</div>
                <div style="font-size:12px;color:var(--ink-3)" class="sensitive">${esc(item.display_name)} · 共 ${rows.length} 条${ann.account_label ? ` · ${esc(ann.account_label)}` : ""}${hasUnmarked ? " · 含未标注币种记录" : ""}</div>
              </div>
            </div>
            <div class="csv-ws-tools">
              ${hasUnmarked || defCur ? `<select class="ghost-select" data-csv-default-cur="${cIdx}" title="为未标注币种的流水行指定加入账本时的默认币种" aria-label="未标注币种流水的默认币种">${renderCsvCurrencyOptionsHtml(defCur)}</select>` : ""}
              <div class="search-capsule" style="width:200px">
                <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><circle cx="11" cy="11" r="7"/><path d="m20 20-3.5-3.5"/></svg>
                <input type="search" data-csv-filter-q="${cIdx}" placeholder="筛选商户、说明或分类…">
              </div>
              <label class="check-row compact">
                <input type="checkbox" data-csv-filter-exp="${cIdx}" checked>
                <span>仅看支出</span>
              </label>
              <button type="button" class="btn btn-soft btn-sm" data-csv-open-detail="${esc(item.source_id)}">原件与详情</button>
            </div>
          </div>
          ${truncMsg ? `<div class="csv-trunc-banner">${esc(truncMsg)}</div>` : ""}
          <div style="overflow-x:auto">
            <table class="csv-ws-table">
              <thead>
                <tr>
                  <th>日期</th>
                  <th>商户</th>
                  <th>商品说明与分类</th>
                  <th class="right">金额</th>
                  <th class="right">操作</th>
                </tr>
              </thead>
              <tbody data-csv-tbody="${cIdx}"></tbody>
            </table>
          </div>
          <div class="csv-ws-foot" data-csv-foot="${cIdx}"></div>
        </section>
      `;
    }).join("");

    stage.innerHTML = `<div class="csv-workspace-stack">${cardsHtml}</div>`;

    const allVaultItems = state.workspace?.items || [];

    list.forEach((item, cIdx) => {
      const allRows = (item.candidates || [])
        .filter((c) => c.kind === "csv_transaction")
        .map((c) => ({ ...c.value, raw_line: c.excerpt }));
      const tbody = stage.querySelector(`[data-csv-tbody="${cIdx}"]`);
      const foot = stage.querySelector(`[data-csv-foot="${cIdx}"]`);
      const qInput = stage.querySelector(`[data-csv-filter-q="${cIdx}"]`);
      const expChk = stage.querySelector(`[data-csv-filter-exp="${cIdx}"]`);
      const defCurSel = stage.querySelector(`[data-csv-default-cur="${cIdx}"]`);
      const uiState = state.csvUiState.get(item.source_id) || { q: "", expOnly: true, limit: 100, defaultCurrency: "" };
      state.csvUiState.set(item.source_id, uiState);
      qInput.value = uiState.q;
      expChk.checked = uiState.expOnly;
      if (defCurSel) defCurSel.value = uiState.defaultCurrency || "";

      const paintRows = () => {
        uiState.q = qInput.value || "";
        uiState.expOnly = expChk.checked;
        if (defCurSel) uiState.defaultCurrency = defCurSel.value || "";
        const q = uiState.q.trim().toLowerCase();
        const expOnly = uiState.expOnly;
        const filtered = allRows.filter((r) => {
          const dMeta = csvRowDirectionMeta(r);
          if (expOnly && dMeta.nonExpense) return false;
          if (q && !`${r.merchant || ""} ${r.description || ""} ${r.category || ""} ${r.payment_method || ""} ${r.status || ""} ${r.date || ""} ${r.amount_text || ""}`.toLowerCase().includes(q)) return false;
          return true;
        });

        const sums = {};
        let unmarkedCents = 0;
        for (const r of filtered) {
          const c = String(r.currency || "").trim().toUpperCase() || uiState.defaultCurrency || "";
          const cents = amountToCents(r.amount_text);
          if (c) sums[c] = (sums[c] || 0) + cents;
          else unmarkedCents += cents;
        }
        const sumParts = Object.entries(sums).map(([c, v]) => formatMoney(c, centsToText(v)));
        if (unmarkedCents > 0) sumParts.push(`未标注币种 ${formatWithCommas(centsToText(unmarkedCents))}`);
        const sumText = sumParts.join(" · ") || "—";
        const shownCount = Math.min(filtered.length, uiState.limit);
        const moreBtn = filtered.length > shownCount
          ? ` <button type="button" class="btn btn-soft btn-sm" data-csv-more="${cIdx}" style="margin-left:8px">加载更多（剩余 ${filtered.length - shownCount} 条）</button>`
          : "";
        foot.innerHTML = `<span>当前显示 <strong>${shownCount}</strong> / ${filtered.length} 条${expOnly ? "支出" : "记录"}${moreBtn}</span><span>合计 <strong class="sensitive">${esc(sumText)}</strong></span>`;
        const moreEl = foot.querySelector(`[data-csv-more="${cIdx}"]`);
        if (moreEl) {
          moreEl.addEventListener("click", () => {
            uiState.limit += 150;
            paintRows();
          });
        }

        if (!filtered.length) {
          tbody.innerHTML = `<tr><td colspan="5" style="text-align:center;color:var(--ink-3);padding:24px">没有符合条件的流水记录</td></tr>`;
          return;
        }
        tbody.innerHTML = filtered.slice(0, uiState.limit).map((r, rIdx) => {
          const match = findCsvMatch(r, allVaultItems, item.source_id, uiState.defaultCurrency);
          const dMeta = csvRowDirectionMeta(r);
          let actBtn = "";
          if (match && match.kind === "exact") {
            actBtn = `<button type="button" class="csv-added-btn" data-ws-open-existing="${esc(match.item.source_id)}">${ICO.check} 已在账本</button>`;
          } else if (dMeta.nonExpense) {
            actBtn = `<span class="micro-pill ${dMeta.pill}">${esc(dMeta.label)} · 不计支出</span>`;
          } else {
            const softHint = match && match.kind === "fuzzy"
              ? `<button type="button" class="csv-soft-link" data-ws-open-existing="${esc(match.item.source_id)}" title="账本中已有同日同商户同金额记录，点击核对">疑似已有</button>`
              : "";
            actBtn = `<span class="csv-soft-row">${softHint}<button type="button" class="btn btn-soft btn-sm" data-ws-promote="${rIdx}">加入账本</button></span>`;
          }
          const metaTags = [];
          if (r.category) metaTags.push(`<span class="micro-pill slate">${esc(r.category)}</span>`);
          if (r.payment_method) metaTags.push(`<span>${esc(r.payment_method)}</span>`);
          if (r.status) metaTags.push(`<span>${esc(r.status)}</span>`);
          return `
            <tr>
              <td style="font-size:12px;color:var(--ink-3);white-space:nowrap" class="num">${esc(r.date || "—")}</td>
              <td style="font-weight:600">${esc(r.merchant || "未标注商户")}</td>
              <td style="color:var(--ink-2)">
                <div>${esc(r.description || "—")}</div>
                ${metaTags.length ? `<div class="csv-meta-tags">${metaTags.join("")}</div>` : ""}
              </td>
              <td class="right sensitive num" style="font-weight:700;white-space:nowrap">${formatCsvAmountHtml(r, uiState.defaultCurrency)}</td>
              <td class="right">${actBtn}</td>
            </tr>
          `;
        }).join("");

        tbody.querySelectorAll("[data-ws-open-existing]").forEach((btn) => {
          btn.addEventListener("click", () => {
            const found = allVaultItems.find((i) => i.source_id === btn.getAttribute("data-ws-open-existing"));
            if (found) openDrawer(found);
          });
        });

        tbody.querySelectorAll("[data-ws-promote]").forEach((btn) => {
          btn.addEventListener("click", async () => {
            const r = filtered[Number(btn.getAttribute("data-ws-promote"))];
            if (!r) return;
            const effectiveCur = String(r.currency || "").trim().toUpperCase() || uiState.defaultCurrency || "";
            if (!effectiveCur) {
              showToast("该流水未标注币种，请先在上方选择默认币种后再加入账本", "error");
              if (defCurSel) defCurSel.focus();
              return;
            }
            btn.disabled = true;
            btn.textContent = "加入中…";
            try {
              const res = await api("POST", "/api/csv/promote", {
                parent_source_id: item.source_id,
                row_number: r.row_number,
                merchant: r.merchant || "",
                description: r.description || "",
                date: r.date || "",
                currency: effectiveCur,
                amount_text: r.amount_text || "",
                direction: r.direction || "",
                billing_cycle: "unknown",
                category: r.category || undefined,
                account_label: r.account_hint || undefined,
                raw_line: r.raw_line || "",
              });
              showToast(res.storage_reused ? "这条流水已经加过，已跳过重复" : `已将「${r.merchant || "该笔流水"}」加入账本`, "ok");
              await refreshWorkspace();
            } catch (err) {
              showToast(err.message, "error");
              btn.disabled = false;
              btn.textContent = "加入账本";
            }
          });
        });
      };

      qInput.addEventListener("input", () => { uiState.limit = 100; paintRows(); });
      expChk.addEventListener("change", () => { uiState.limit = 100; paintRows(); });
      if (defCurSel) defCurSel.addEventListener("change", () => { uiState.defaultCurrency = defCurSel.value || ""; paintRows(); });
      paintRows();
    });

    stage.querySelectorAll("[data-csv-open-detail]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const found = (state.workspace.items || []).find((i) => i.source_id === btn.getAttribute("data-csv-open-detail"));
        if (found) openDrawer(found, "evidence");
      });
    });
  }

  function renderTableView(list, stage) {
    const targetCur = effectiveFxTarget(state.workspace);
    const rows = list.map((item) => {
      const ann = item.annotation || {};
      const amtVal = item.amount_fact ? item.amount_fact.value : null;
      const perVal = item.period_fact ? item.period_fact.value : null;
      const flags = item.status_flags || {};
      const kind = ann.asset_kind || "general";
      const kindMeta = ASSET_KIND_META[kind] || ASSET_KIND_META.general;
      const title = ann.vendor || item.display_name;
      const brand = brandStyleFor(title);
      const equiv = amtVal?.amount_text ? formatNormalizedEquiv(amtVal.currency, amtVal.amount_text, targetCur) : "";

      let amtHtml = amtVal?.amount_text
        ? `<span class="sensitive num" style="font-weight:700">${esc(formatMoney(amtVal.currency, amtVal.amount_text))}</span>`
        : flags.is_csv_statement ? `<span class="micro-pill slate">${item.csv_row_count} 条流水</span>` : `<span style="color:var(--amber);font-weight:600">待补录</span>`;
      if (item.price_drift) {
        const up = item.price_drift.direction === "up";
        amtHtml += ` <span class="micro-pill ${up ? "rose" : "green"}">${up ? `+${Math.abs(item.price_drift.pct_change)}%` : `-${Math.abs(item.price_drift.pct_change)}%`}</span>`;
      }
      if (equiv) {
        amtHtml += `<span class="tbl-equiv sensitive num" title="按本地汇率估算，原币种不变">${esc(equiv)}</span>`;
      }

      let dateStr = perVal?.period_start ? `${perVal.period_start} — ${perVal.period_end}` : ann.bill_date || "—";
      if (kind === "hardware" && ann.warranty_end) dateStr = `保修至 ${ann.warranty_end}`;

      const acts = [];
      if (kind === "license" && ann.license_key) acts.push(`<button type="button" class="copy-key-pill" data-copy-key-sid="${esc(item.source_id)}">${ICO.copy} 密钥</button>`);
      const reimb = ann.reimburse_status && ann.reimburse_status !== "none" ? ann.reimburse_status : kind === "reimbursable" ? "pending" : null;
      if (reimb && REIMBURSE_META[reimb]) acts.push(`<button type="button" class="stamp-btn ${REIMBURSE_META[reimb].cls}" data-reimb-sid="${esc(item.source_id)}" data-reimb-cur="${esc(reimb)}">${REIMBURSE_META[reimb].label} ${ICO.refresh}</button>`);

      return `
        <tr tabindex="0" role="button" data-source-id="${esc(item.source_id)}">
          <td>
            <div class="tbl-id">
              <div class="brand-badge brand-badge-sm" style="background:${brand.bg}">${esc(brand.mark)}</div>
              <div>
                <strong>${esc(title)}</strong>
                <small class="sensitive">${esc([ann.plan_name, ann.account_label].filter(Boolean).join(" · "))}</small>
              </div>
            </div>
          </td>
          <td><span class="micro-pill ${kindMeta.pill}">${esc(kindMeta.label)}</span></td>
          <td style="color:var(--ink-2)">${esc(formatCycleLabel(subscriptionOfItem(item)?.billing_cycle || ann.billing_cycle, subscriptionOfItem(item)?.cadence_unit, subscriptionOfItem(item)?.cadence_count))}</td>
          <td class="right">${amtHtml}</td>
          <td style="font-size:12px;color:var(--ink-3);white-space:nowrap">${esc(dateStr)}</td>
          <td class="right"><div class="btn-row" style="justify-content:flex-end">${acts.join("") || (item.object_intact !== false ? "" : `<span class="micro-pill rose">校验异常</span>`)}</div></td>
        </tr>
      `;
    }).join("");

    const nameColTitle = state.collection === "subscription" ? `名称（共 ${list.length} 张账单）` : "名称";
    stage.innerHTML = `
      <div class="table-sheet">
        <table class="clean-table">
          <thead><tr><th>${nameColTitle}</th><th>类型</th><th>周期</th><th class="right">金额</th><th>日期 / 保修</th><th class="right">操作</th></tr></thead>
          <tbody>${rows}</tbody>
        </table>
      </div>
    `;
    bindStageActions(stage);
  }

  function bindStageActions(stage) {
    stage.querySelectorAll("[data-open-csv-view]").forEach((btn) => {
      btn.addEventListener("click", (e) => {
        e.stopPropagation();
        state.collection = "csv";
        renderAssetsPane(state.workspace);
      });
    });
    stage.querySelectorAll("[data-open-triage]").forEach((btn) => {
      btn.addEventListener("click", (e) => {
        e.stopPropagation();
        navigateTo("triage");
      });
    });
    stage.querySelectorAll("[data-copy-key-sid]").forEach((btn) => {
      btn.addEventListener("click", (e) => {
        e.stopPropagation();
        const found = (state.workspace.items || []).find((i) => i.source_id === btn.getAttribute("data-copy-key-sid"));
        if (found?.annotation?.license_key) copyLicenseKey(found.annotation.vendor || found.display_name, found.annotation.license_key, btn);
      });
    });
    stage.querySelectorAll("[data-reimb-sid]").forEach((btn) => {
      btn.addEventListener("click", (e) => {
        e.stopPropagation();
        cycleReimburseStatus(btn.getAttribute("data-reimb-sid"), btn.getAttribute("data-reimb-cur"));
      });
    });
    stage.querySelectorAll("[data-source-id]").forEach((el) => {
      const openItem = () => {
        const found = (state.workspace.items || []).find((i) => i.source_id === el.getAttribute("data-source-id"));
        if (found) openDrawer(found);
      };
      el.addEventListener("click", openItem);
      el.addEventListener("keydown", (e) => {
        if ((e.key === "Enter" || e.key === " ") && e.target === el) {
          e.preventDefault();
          openItem();
        }
      });
    });
  }

  // --- View B: 70/30 Split Timeline Calendar + Month Agenda (1B Phased + 2A Normalized) ---
  function renderCalendarPane(ws) {
    const pane = $("pane-calendar");
    const year = state.calendarYear;
    const month = state.calendarMonth;
    const baseCur = effectiveBaseCurrency(ws);
    if (state.activeNav === "calendar") markScene(`calendar|${year}-${month}|${baseCur}`);
    const startWeekday = new Date(year, month, 1).getDay();
    const daysInMonth = new Date(year, month + 1, 0).getDate();
    const prevMonthDays = new Date(year, month, 0).getDate();
    const today = new Date();
    const monthStartIso = `${year}-${String(month + 1).padStart(2, "0")}-01`;
    const monthEndIso = `${year}-${String(month + 1).padStart(2, "0")}-${String(daysInMonth).padStart(2, "0")}`;

    const eventsByDay = {};
    const agenda = [];
    const addEvt = (day, evt) => {
      if (!eventsByDay[day]) eventsByDay[day] = [];
      eventsByDay[day].push(evt);
      agenda.push({ day, ...evt });
    };

    // 记录每个订阅本月是否已有真实已录账单（避免同日/同月重复推算）
    const realSubMonthMap = new Map(); // subKeyOrId -> Set<day>
    const linkedSourceIds = new Set();
    for (const sub of ws.subscriptions || []) {
      for (const sid of sub.linked_source_ids || []) linkedSourceIds.add(sid);
      if (sub.latest_source_id) linkedSourceIds.add(sub.latest_source_id);
    }

    // 1. 先绘制所有历史已录真实账单与硬件保修截止日
    for (const item of ws.items || []) {
      const ann = item.annotation || {};
      const amtVal = item.amount_fact?.value;
      const perVal = item.period_fact?.value;
      const sub = subscriptionOfItem(item);
      const title = sub?.vendor || ann.vendor || item.display_name;

      if (ann.warranty_end && /^\d{4}-\d{2}-\d{2}$/.test(ann.warranty_end)) {
        const [wy, wm, wd] = ann.warranty_end.split("-").map(Number);
        if (wy === year && wm === month + 1) {
          addEvt(wd, { kind: "warranty", source_id: item.source_id, title, money: "保修截止", sub: "硬件保修日" });
        }
      }
      if (!amtVal?.amount_text) continue;
      const money = formatMoneyShort(amtVal.currency, amtVal.amount_text);
      const cents = amountToCents(amtVal.amount_text);
      const realDateStr = ann.bill_date || perVal?.period_start;
      if (realDateStr && /^\d{4}-\d{2}-\d{2}$/.test(realDateStr)) {
        const [ry, rm, rd] = realDateStr.split("-").map(Number);
        if (ry === year && rm === month + 1) {
          addEvt(rd, {
            kind: "real",
            source_id: item.source_id,
            title,
            money,
            currency: amtVal.currency,
            cents,
            sub: (sub?.account_label || ann.account_label) ? `账单日 · ${sub?.account_label || ann.account_label}` : "账单日",
          });
          const key = sub ? `sub|${sub.subscription_id}` : subscriptionIdentityKey(item);
          if (!realSubMonthMap.has(key)) realSubMonthMap.set(key, new Set());
          realSubMonthMap.get(key).add(rd);
        }
      }
    }

    // 2. 用一等订阅计划 `ws.subscriptions` 按阶段推算未来/当月扣费（支持优惠→原价切换、到期不续与取消生效日）
    for (const sub of ws.subscriptions || []) {
      const st = sub.lifecycle_status || "active";
      if (st === "cancelled" || st === "paused") continue;
      const sid = sub.latest_source_id || sub.linked_source_ids?.[0] || "";
      const key = `sub|${sub.subscription_id}`;
      const realDays = realSubMonthMap.get(key) || new Set();
      const spec = cycleSpecFromBillingCycle(sub.billing_cycle, sub.cadence_unit, sub.cadence_count);
      if (!spec) continue;

      // 若已取消续费且取消生效日在本月，标注“可用至今日”
      if (st === "cancel_at_period_end" && sub.cancel_effective_date && sub.cancel_effective_date >= monthStartIso && sub.cancel_effective_date <= monthEndIso) {
        const cd = Number(sub.cancel_effective_date.slice(8, 10));
        addEvt(cd, {
          kind: "warranty",
          source_id: sid,
          title: sub.vendor || "订阅",
          money: "到期停续",
          sub: "已取消自动续费 · 服务可用至本日",
        });
        continue;
      }

      const startAnchor = sub.next_billing_date || sub.anchor_date;
      if (!startAnchor || !/^\d{4}-\d{2}-\d{2}$/.test(startAnchor)) continue;

      // 到期不续仅推算单次 upcoming（不再无限循环）
      if (sub.auto_renew === false || st === "cancel_at_period_end") {
        if (startAnchor >= monthStartIso && startAnchor <= monthEndIso) {
          const dDay = Number(startAnchor.slice(8, 10));
          if (!realDays.has(dDay)) {
            const ph = activePhaseForDate(sub, startAnchor);
            const cur = ph?.currency || sub.upcoming_currency || "CNY";
            const amtText = ph?.amount_text || sub.upcoming_amount_text || "";
            if (amtText) {
              addEvt(dDay, {
                kind: "projected",
                source_id: sid,
                title: sub.vendor || "订阅",
                money: formatMoneyShort(cur, amtText),
                currency: cur,
                cents: amountToCents(amtText),
                sub: `${st === "cancel_at_period_end" ? "到期前末期" : "到期不续"}${sub.account_label ? ` · ${sub.account_label}` : ""}`,
              });
            }
          }
        }
        continue;
      }

      // 周期自动续费：优先基于原始 anchor_date 步进（避免 1/31→2/28→3/28 月末漂移），再过滤 >= startAnchor 落在本月的预计扣费日
      const hasValidSeriesAnchor = !sub.next_billing_date_override
        && sub.anchor_date
        && /^\d{4}-\d{2}-\d{2}$/.test(sub.anchor_date)
        && sub.anchor_date <= startAnchor;
      let seriesAnchor = hasValidSeriesAnchor ? sub.anchor_date : startAnchor;
      let cursor = seriesAnchor;
      let step = 0;
      const maxSteps = spec.unit === "day" ? 900 : 240;
      // 若 startAnchor 晚于本月，直接跳过
      if (startAnchor > monthEndIso) continue;
      const floorIso = startAnchor > monthStartIso ? startAnchor : monthStartIso;
      while (cursor < floorIso && step < maxSteps) {
        step += 1;
        cursor = shiftCadence(seriesAnchor, spec.unit, spec.count, step);
      }
      if (cursor < floorIso && seriesAnchor !== startAnchor) {
        seriesAnchor = startAnchor;
        cursor = startAnchor;
        step = 0;
        while (cursor < floorIso && step < maxSteps) {
          step += 1;
          cursor = shiftCadence(seriesAnchor, spec.unit, spec.count, step);
        }
      }
      while (cursor >= monthStartIso && cursor <= monthEndIso && step < maxSteps) {
        if (sub.cancel_effective_date && cursor > sub.cancel_effective_date) break;
        const dDay = Number(cursor.slice(8, 10));
        // 若本月已有该订阅真实账单，仅当周付/日付多期且不同日才补后续推算
        const skipDuplicate = realDays.size > 0 && (spec.unit === "month" || spec.unit === "year" || realDays.has(dDay));
        if (!skipDuplicate) {
          const ph = activePhaseForDate(sub, cursor);
          const cur = ph?.currency || sub.upcoming_currency || "CNY";
          const amtText = ph?.amount_text || sub.upcoming_amount_text || "";
          if (amtText) {
            const isStepUp = Boolean(
              ph?.is_stepup
              && sub.phase_transition_date
              && cursor >= sub.phase_transition_date
              && sub.phase_transition_date >= monthStartIso
              && sub.phase_transition_date <= monthEndIso
            );
            const isPostStepRegular = Boolean(ph?.is_stepup);
            const phaseHint = isStepUp
              ? (sub.current_phase?.phase_kind === "trial" ? "试用转正" : "恢复原价")
              : isPostStepRegular
                ? "原价续费"
                : ph?.phase_kind === "promo"
                  ? "优惠期续费"
                  : ph?.phase_kind === "trial"
                    ? "试用期"
                    : "预计扣费";
            addEvt(dDay, {
              kind: isStepUp ? "stepup" : "projected",
              tag: isStepUp ? (sub.current_phase?.phase_kind === "trial" ? "转正" : "恢复原价") : "",
              shortTag: isStepUp ? "↑" : "",
              source_id: sid,
              title: sub.vendor || "订阅",
              money: formatMoneyShort(cur, amtText),
              currency: cur,
              cents: amountToCents(amtText),
              sub: `${phaseHint}${sub.account_label ? ` · ${sub.account_label}` : ""}`,
            });
          }
        }
        step += 1;
        cursor = shiftCadence(seriesAnchor, spec.unit, spec.count, step);
      }
    }

    // 3. 兜底：若存在尚未关联 `ws.subscriptions` 的旧订阅记录，按修复后的月末+1与同日稳定排序推算
    const legacyLatest = new Map();
    for (const item of ws.items || []) {
      if (linkedSourceIds.has(item.source_id)) continue;
      const ann = item.annotation || {};
      const amtVal = item.amount_fact?.value;
      if (ann.asset_kind !== "subscription" || !amtVal?.amount_text || !cycleSpecFromBillingCycle(ann.billing_cycle)) continue;
      const key = subscriptionIdentityKey(item);
      const prev = legacyLatest.get(key);
      if (!prev || compareItemsNewestFirst(item, prev) < 0) legacyLatest.set(key, item);
    }
    for (const [subKey, item] of legacyLatest.entries()) {
      const ann = item.annotation || {};
      const amtVal = item.amount_fact?.value;
      const perVal = item.period_fact?.value;
      const spec = cycleSpecFromBillingCycle(ann.billing_cycle);
      if (!spec || !amtVal?.amount_text) continue;
      const realDays = realSubMonthMap.get(subKey) || new Set();
      const hasPeriodEnd = Boolean(perVal?.period_end && /^\d{4}-\d{2}-\d{2}$/.test(perVal.period_end));
      const baseAnchor = hasPeriodEnd
        ? (perVal.period_start && perVal.period_end >= perVal.period_start ? addDaysIso(perVal.period_end, 1) : perVal.period_end)
        : (ann.bill_date || perVal?.period_start);
      if (!baseAnchor || !/^\d{4}-\d{2}-\d{2}$/.test(baseAnchor)) continue;
      let cursor = hasPeriodEnd ? baseAnchor : shiftCadence(baseAnchor, spec.unit, spec.count, 1);
      if (cursor > monthEndIso) continue;
      let step = hasPeriodEnd ? 0 : 1;
      while (cursor < monthStartIso && step < 240) {
        step += 1;
        cursor = shiftCadence(baseAnchor, spec.unit, spec.count, step);
      }
      while (cursor >= monthStartIso && cursor <= monthEndIso && step < 240) {
        const dDay = Number(cursor.slice(8, 10));
        const skipDup = realDays.size > 0 && (spec.unit === "month" || spec.unit === "year" || realDays.has(dDay));
        if (!skipDup) {
          addEvt(dDay, {
            kind: "projected",
            source_id: item.source_id,
            title: ann.vendor || item.display_name,
            money: formatMoneyShort(amtVal.currency, amtVal.amount_text),
            currency: amtVal.currency,
            cents: amountToCents(amtVal.amount_text),
            sub: ann.account_label ? `按周期推算 · ${ann.account_label}` : "按周期推算",
          });
        }
        step += 1;
        cursor = shiftCadence(baseAnchor, spec.unit, spec.count, step);
      }
    }

    agenda.sort((a, b) => a.day - b.day);
    const realTotals = {};
    const projTotals = {};
    for (const ev of agenda) {
      if (!ev.currency || !ev.cents) continue;
      if (ev.kind === "real") realTotals[ev.currency] = (realTotals[ev.currency] || 0) + ev.cents;
      else if (ev.kind === "projected" || ev.kind === "stepup") projTotals[ev.currency] = (projTotals[ev.currency] || 0) + ev.cents;
    }
    const realEntries = Object.entries(realTotals).filter(([, c]) => c > 0);
    const projEntries = Object.entries(projTotals).filter(([, c]) => c > 0);
    const normReal = sumNormalizedEntries(realEntries, baseCur);
    const normProj = sumNormalizedEntries(projEntries, baseCur);

    const monthFootHtml = (realEntries.length || projEntries.length)
      ? `
        <div class="agenda-total-foot">
          ${realEntries.length ? `
            <div class="agenda-total-row">
              <span>${month + 1} 月已录账单（${esc(baseCur)}）</span>
              <strong class="sensitive">${normReal.foreignConverted ? "≈ " : ""}${esc(formatMoneyShort(baseCur, centsToText(normReal.totalCents)))}</strong>
            </div>
            ${normReal.foreignConverted ? `<div style="font-size:11px;color:var(--ink-3);text-align:right" class="sensitive">原币种：${esc(realEntries.map(([c, v]) => formatMoneyShort(c, centsToText(v))).join(" + "))}</div>` : ""}
          ` : ""}
          ${projEntries.length ? `
            <div class="agenda-total-row" style="margin-top:${realEntries.length ? "6px" : "0"}">
              <span>${month + 1} 月预计扣费（${esc(baseCur)}）</span>
              <strong class="sensitive">${normProj.foreignConverted ? "≈ " : ""}${esc(formatMoneyShort(baseCur, centsToText(normProj.totalCents)))}</strong>
            </div>
            ${normProj.foreignConverted ? `<div style="font-size:11px;color:var(--ink-3);text-align:right" class="sensitive">原币种：${esc(projEntries.map(([c, v]) => formatMoneyShort(c, centsToText(v))).join(" + "))}</div>` : ""}
          ` : ""}
        </div>
      `
      : "";

    let cells = ["周日", "周一", "周二", "周三", "周四", "周五", "周六"].map((w) => `<div class="cal-wk">${w}</div>`).join("");
    for (let i = startWeekday - 1; i >= 0; i--) cells += `<div class="cal-cell other"><div class="cal-day">${prevMonthDays - i}</div></div>`;
    for (let d = 1; d <= daysInMonth; d++) {
      const isToday = today.getFullYear() === year && today.getMonth() === month && today.getDate() === d;
      const evts = eventsByDay[d] || [];
      const dayIso = `${year}-${String(month + 1).padStart(2, "0")}-${String(d).padStart(2, "0")}`;
      cells += `
        <div class="cal-cell ${isToday ? "today" : ""}">
          <div class="cal-day-row">
            <span class="cal-day">${d}${isToday ? " · 今天" : ""}</span>
            <button type="button" class="cal-add-btn" data-cal-add-date="${dayIso}" title="在 ${dayIso} 记一笔">+</button>
          </div>
          ${evts.map((ev) => `<button type="button" class="cal-evt ${ev.kind}" data-cal-sid="${esc(ev.source_id)}" title="${esc(ev.title)}${ev.tag ? ` · ${esc(ev.tag)}` : ""} ${esc(ev.money)}"><span class="cal-evt-name">${esc(ev.title)}</span>${ev.shortTag ? `<span class="cal-evt-tag" aria-label="${esc(ev.tag || "涨价")}">${esc(ev.shortTag)}</span>` : ""}<span class="${ev.kind === "warranty" ? "" : "sensitive num"}">${esc(ev.money)}</span></button>`).join("")}
        </div>
      `;
    }
    const trailing = (7 - ((startWeekday + daysInMonth) % 7)) % 7;
    for (let nd = 1; nd <= trailing; nd++) cells += `<div class="cal-cell other"><div class="cal-day">${nd}</div></div>`;

    const agendaHtml = agenda.length === 0
      ? `<p class="folio-p">本月没有账单、预计扣费或保修到期。</p>`
      : `<div class="agenda-list">${agenda.map((ev) => `
          <div class="agenda-row" tabindex="0" role="button" data-cal-sid="${esc(ev.source_id)}">
            <div style="display:flex;align-items:center;gap:10px;min-width:0">
              <div class="agenda-date-pill">${ev.day}</div>
              <div style="min-width:0">
                <div style="font-weight:700;font-size:13px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap">${esc(ev.title)}${ev.tag ? ` <span class="micro-pill rose" style="margin-left:4px">${esc(ev.tag)}</span>` : ""}</div>
                <div style="font-size:11.5px;color:var(--ink-3)">${esc(ev.sub)}</div>
              </div>
            </div>
            <span class="micro-pill ${ev.kind === "warranty" ? "iris" : ev.kind === "stepup" ? "rose" : ev.kind === "projected" ? "amber" : "slate"} ${ev.kind === "warranty" ? "" : "sensitive num"}">${esc(ev.money)}</span>
          </div>
        `).join("")}</div>`;

    pane.innerHTML = `
      <div class="cal-layout">
        <div class="cal-sheet">
          <div class="cal-header">
            <div class="cal-nav">
              <button type="button" id="cal-prev" class="btn btn-soft btn-sm">上月</button>
              <h3 class="cal-month-title">${year} 年 ${month + 1} 月</h3>
              <button type="button" id="cal-next" class="btn btn-soft btn-sm">下月</button>
              <button type="button" id="cal-today" class="btn btn-ghost btn-sm">本月</button>
            </div>
            <div class="cal-legend">
              <span><i class="ldot real"></i>账单日</span>
              <span><i class="ldot proj"></i>预计扣费</span>
              <span><i class="ldot war"></i>保修 / 停续</span>
            </div>
          </div>
          <div class="cal-grid">${cells}</div>
        </div>

        <aside class="agenda-card">
          <div>
            <h3 class="folio-h3">${month + 1} 月日程（${agenda.length} 项）</h3>
          </div>
          ${agendaHtml}
          ${monthFootHtml}
        </aside>
      </div>
    `;

    assignStagger(pane);
    if (state.calDir) {
      pane.querySelector(".cal-grid")?.classList.add(state.calDir > 0 ? "slide-from-right" : "slide-from-left");
      pane.querySelector(".cal-month-title")?.classList.add("flip");
      state.calDir = 0;
    }

    $("cal-prev").addEventListener("click", () => {
      state.calendarMonth -= 1;
      state.calDir = -1;
      if (state.calendarMonth < 0) { state.calendarMonth = 11; state.calendarYear -= 1; }
      renderCalendarPane(ws);
    });
    $("cal-next").addEventListener("click", () => {
      state.calendarMonth += 1;
      state.calDir = 1;
      if (state.calendarMonth > 11) { state.calendarMonth = 0; state.calendarYear += 1; }
      renderCalendarPane(ws);
    });
    $("cal-today").addEventListener("click", () => {
      const n = new Date();
      const diff = (n.getFullYear() * 12 + n.getMonth()) - (state.calendarYear * 12 + state.calendarMonth);
      state.calDir = Math.sign(diff);
      state.calendarYear = n.getFullYear();
      state.calendarMonth = n.getMonth();
      renderCalendarPane(ws);
    });
    pane.querySelectorAll("[data-cal-sid]").forEach((el) => {
      const openCalItem = () => {
        const sid = el.getAttribute("data-cal-sid");
        if (!sid) return;
        const found = (ws.items || []).find((i) => i.source_id === sid);
        if (found) openDrawer(found);
      };
      el.addEventListener("click", openCalItem);
      el.addEventListener("keydown", (e) => {
        if ((e.key === "Enter" || e.key === " ") && e.target === el) {
          e.preventDefault();
          openCalItem();
        }
      });
    });
    pane.querySelectorAll("[data-cal-add-date]").forEach((btn) => {
      btn.addEventListener("click", (e) => {
        e.stopPropagation();
        openManualModal(btn.getAttribute("data-cal-add-date"));
      });
    });
  }

  // --- View C: Insights, Vendor Folio & Phased Savings Studio (2A Normalized + 4A Scoped) ---
  function buildMiniSparkline(history, strokeColor, fallbackDate) {
    if (!history || history.length < 2) {
      return fallbackDate ? `<span style="font-size:11px;color:var(--ink-3)" class="num">${esc(fallbackDate)}</span>` : "";
    }
    const vals = history.slice(-8).map((h) => h.cents || 0);
    const min = Math.min(...vals);
    const max = Math.max(...vals);
    const span = max - min || 1;
    const w = 64, h = 22;
    const pts = vals.map((v, i) => `${((i / (vals.length - 1)) * w).toFixed(1)},${(h - 3 - ((v - min) / span) * (h - 6)).toFixed(1)}`).join(" ");
    const last = pts.split(" ").pop().split(",");
    return `<svg width="${w}" height="${h}" viewBox="0 0 ${w} ${h}" style="overflow:visible"><polyline fill="none" stroke="${strokeColor}" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" points="${pts}"/><circle cx="${last[0]}" cy="${last[1]}" r="3" fill="${strokeColor}"/></svg>`;
  }

  function itemMatchesInsightsScope(it, scope, excludeReimbursed) {
    if (it.status_flags?.is_csv_statement) return false;
    const amt = it.amount_fact?.value;
    if (!amt?.amount_text || amountToCents(amt.amount_text) <= 0) return false;
    const ann = it.annotation || {};
    const kind = ann.asset_kind || "general";
    if (excludeReimbursed && ann.reimburse_status === "reimbursed") return false;
    if (scope === "subscription") return kind === "subscription";
    if (scope === "one_time") return kind === "license" || kind === "hardware" || kind === "general";
    if (scope === "reimbursable") return kind === "reimbursable" || (ann.reimburse_status && ann.reimburse_status !== "none");
    return true;
  }

  function renderInsightsPane(ws) {
    const pane = $("pane-insights");
    const baseCur = effectiveBaseCurrency(ws);
    const curList = vaultDistinctCurrencies(ws);
    const allPaidItems = (ws.items || []).filter((i) => !i.status_flags?.is_csv_statement && i.amount_fact?.value?.amount_text && amountToCents(i.amount_fact.value.amount_text) > 0);
    if (!allPaidItems.length && !(ws.subscriptions || []).length) {
      pane.innerHTML = `<div class="empty-gallery"><h3>录入几笔账单后，这里会显示统计</h3><p>按主币种统一汇总分类占比、月度趋势、商家累计，以及取消订阅试算。</p></div>`;
      return;
    }

    const scope = state.insightsScope || ws.preferences?.insights_default_scope || "subscription";
    state.insightsScope = scope;
    if (state.insightsCurrency !== "ALL" && !curList.includes(state.insightsCurrency)) {
      state.insightsCurrency = "ALL";
    }
    const isUnified = state.insightsCurrency === "ALL";
    const displayCur = isUnified ? baseCur : state.insightsCurrency;
    if (state.activeNav === "insights") markScene(`insights|${scope}|${state.insightsCurrency}|${baseCur}`);

    const scopedItems = allPaidItems.filter((it) => {
      if (!itemMatchesInsightsScope(it, scope, state.insightsExcludeReimbursed)) return false;
      if (!isUnified && it.amount_fact.value.currency !== displayCur) return false;
      return true;
    });

    // 统一按 displayCur 聚合分类、月份、账号与商家（支持实时切范围与排除已报销）
    const catMap = new Map();
    const accMap = new Map();
    const monthMap = new Map();
    const vendorMap = new Map();
    let scopedTotalCents = 0;
    let scopedHasForeign = false;

    for (const it of scopedItems) {
      const ann = it.annotation || {};
      const sub = subscriptionOfItem(it);
      const amt = it.amount_fact.value;
      const rawCents = amountToCents(amt.amount_text);
      const c = isUnified ? convertCents(rawCents, amt.currency, displayCur) : rawCents;
      if (c === null) continue;
      if (isUnified && amt.currency !== displayCur) scopedHasForeign = true;
      scopedTotalCents += c;

      const cat = sub?.category || ann.category || "未分类";
      catMap.set(cat, (catMap.get(cat) || 0) + c);

      const acc = sub?.account_label || ann.account_label || "未分组";
      const prevAcc = accMap.get(acc) || { name: acc, cents: 0, count: 0 };
      prevAcc.cents += c;
      prevAcc.count += 1;
      accMap.set(acc, prevAcc);

      const dStr = itemDate(it);
      if (dStr && /^\d{4}-\d{2}/.test(dStr)) {
        const ym = dStr.slice(0, 7);
        monthMap.set(ym, (monthMap.get(ym) || 0) + c);
      }

      const vendor = sub?.vendor || ann.vendor || it.display_name;
      const prevV = vendorMap.get(vendor) || {
        vendor,
        cents: 0,
        bill_count: 0,
        asset_kind: ann.asset_kind || "general",
        accounts: new Set(),
        history: [],
        latest_date: "",
        price_drift: null,
      };
      prevV.cents += c;
      prevV.bill_count += 1;
      if (sub?.account_label || ann.account_label) prevV.accounts.add(sub?.account_label || ann.account_label);
      if (dStr) {
        prevV.history.push({ date: dStr, cents: c });
        if (dStr > prevV.latest_date) prevV.latest_date = dStr;
      }
      if (it.price_drift && !prevV.price_drift) prevV.price_drift = it.price_drift;
      vendorMap.set(vendor, prevV);
    }

    const catRows = [...catMap.entries()].map(([name, cents]) => ({ name, cents, amount_text: centsToText(cents) })).sort((a, b) => b.cents - a.cents);
    const accRows = [...accMap.values()].map((r) => ({ ...r, amount_text: centsToText(r.cents) })).sort((a, b) => b.cents - a.cents);
    const monthRows = [...monthMap.entries()].sort((a, b) => a[0].localeCompare(b[0])).map(([month, cents]) => ({ month, cents, amount_text: centsToText(cents) }));
    const vendorRows = [...vendorMap.values()]
      .map((v) => ({
        ...v,
        accounts: [...v.accounts],
        total_text: centsToText(v.cents),
        history: v.history.sort((a, b) => a.date.localeCompare(b.date)),
      }))
      .sort((a, b) => b.cents - a.cents);

    // 订阅常态指标 & 待报销指标
    const activeSubGroups = (state.groups || []).filter((g) => g.kind === "subscription" && g.isActive && (isUnified || g.currency === displayCur));
    const recSummary = normalizedRecurringSummary(activeSubGroups, displayCur);
    const reimbPendingEntries = {};
    for (const it of allPaidItems) {
      const st = reimbStatusOf(it);
      if (st && st !== "reimbursed") {
        const a = it.amount_fact.value;
        if (!isUnified && a.currency !== displayCur) continue;
        reimbPendingEntries[a.currency] = (reimbPendingEntries[a.currency] || 0) + amountToCents(a.amount_text);
      }
    }
    const normReimbPend = sumNormalizedEntries(Object.entries(reimbPendingEntries), displayCur);

    const approxPrefix = (foreign) => (isUnified && foreign ? "≈ " : "");
    const kpiHtml = scope === "subscription"
      ? `
        <div class="ins-kpis-grid">
          <div class="ins-kpi-card">
            <span class="ins-kpi-k">当期订阅月均（${esc(displayCur)}）</span>
            <span class="ins-kpi-v sensitive">${esc(approxPrefix(recSummary.hasForeign))}${esc(formatMoneyShort(displayCur, centsToText(recSummary.currentMonthlyCents)))}</span>
            <span class="ins-kpi-sub">${activeSubGroups.length} 项在订订阅</span>
          </div>
          <div class="ins-kpi-card">
            <span class="ins-kpi-k">优惠后常态月均</span>
            <span class="ins-kpi-v sensitive">${esc(approxPrefix(recSummary.hasForeign))}${esc(formatMoneyShort(displayCur, centsToText(recSummary.regularMonthlyCents)))}</span>
            <span class="ins-kpi-sub">${recSummary.regularMonthlyCents > recSummary.currentMonthlyCents ? `比当期高 ${formatMoneyShort(displayCur, centsToText(recSummary.regularMonthlyCents - recSummary.currentMonthlyCents))}/月` : "当前均为常态价"}</span>
          </div>
          <div class="ins-kpi-card">
            <span class="ins-kpi-k">未来 12 个月预计</span>
            <span class="ins-kpi-v sensitive">${esc(approxPrefix(recSummary.hasForeign))}${esc(formatMoneyShort(displayCur, centsToText(recSummary.forward12mCents)))}</span>
            <span class="ins-kpi-sub">已含优惠到期与个人分摊</span>
          </div>
          <div class="ins-kpi-card">
            <span class="ins-kpi-k">订阅历史已录合计</span>
            <span class="ins-kpi-v sensitive">${esc(approxPrefix(scopedHasForeign))}${esc(formatMoneyShort(displayCur, centsToText(scopedTotalCents)))}</span>
            <span class="ins-kpi-sub">共 ${scopedItems.length} 笔已录账单</span>
          </div>
        </div>
      `
      : `
        <div class="ins-kpis-grid">
          <div class="ins-kpi-card">
            <span class="ins-kpi-k">当前范围合计（${esc(displayCur)}）</span>
            <span class="ins-kpi-v sensitive">${esc(approxPrefix(scopedHasForeign))}${esc(formatMoneyShort(displayCur, centsToText(scopedTotalCents)))}</span>
            <span class="ins-kpi-sub">共 ${scopedItems.length} 笔记录</span>
          </div>
          <div class="ins-kpi-card">
            <span class="ins-kpi-k">在订订阅月均</span>
            <span class="ins-kpi-v sensitive">${esc(approxPrefix(recSummary.hasForeign))}${esc(formatMoneyShort(displayCur, centsToText(recSummary.currentMonthlyCents)))}</span>
            <span class="ins-kpi-sub">${activeSubGroups.length} 项在订</span>
          </div>
          <div class="ins-kpi-card">
            <span class="ins-kpi-k">未来 12 月订阅预计</span>
            <span class="ins-kpi-v sensitive">${esc(approxPrefix(recSummary.hasForeign))}${esc(formatMoneyShort(displayCur, centsToText(recSummary.forward12mCents)))}</span>
            <span class="ins-kpi-sub">仅统计在订周期订阅</span>
          </div>
          <div class="ins-kpi-card">
            <span class="ins-kpi-k">待报销 / 在途</span>
            <span class="ins-kpi-v sensitive">${esc(approxPrefix(normReimbPend.foreignConverted))}${esc(formatMoneyShort(displayCur, centsToText(normReimbPend.totalCents)))}</span>
            <span class="ins-kpi-sub">${state.insightsExcludeReimbursed ? "下方图表已排除已到账报销" : "可勾选上方「排除已报销」"}</span>
          </div>
        </div>
      `;

    const palette = getChartPalette();
    const totalCat = catRows.reduce((s, r) => s + (r.cents || 0), 0) || 1;
    const r = 66, circ = 2 * Math.PI * r;
    let offset = 0;
    const slicesSvg = catRows.map((row, idx) => {
      const frac = row.cents / totalCat;
      const dash = Math.max(2, frac * circ);
      const seg = `<circle class="donut-seg" cx="85" cy="85" r="${r}" fill="none" stroke="${palette[idx % palette.length]}" stroke-width="16" stroke-dasharray="${dash.toFixed(2)} ${(circ - dash).toFixed(2)}" stroke-dashoffset="${(-offset).toFixed(2)}" transform="rotate(-90 85 85)" data-cat-slice="${esc(row.name)}" data-cat-amt="${esc(row.amount_text)}" data-cat-pct="${Math.round(frac * 100)}" />`;
      offset += dash;
      return seg;
    }).join("");

    const legendHtml = catRows.length
      ? catRows.map((row, idx) => `
        <div class="legend-row" tabindex="0" role="button" data-jump-cat="${esc(row.name)}">
          <div class="legend-l"><span class="swatch" style="background:${palette[idx % palette.length]}"></span><span>${esc(row.name)}</span></div>
          <strong class="sensitive num">${esc(approxPrefix(scopedHasForeign))}${esc(formatMoneyShort(displayCur, row.amount_text))} · ${Math.round((row.cents / totalCat) * 100)}%</strong>
        </div>
      `).join("")
      : `<p class="folio-p">当前筛选范围内暂无分类支出。</p>`;

    const maxMonth = Math.max(...monthRows.map((m) => m.cents || 0), 1);
    const barsHtml = monthRows.length === 0
      ? `<p class="folio-p" style="margin-top:12px">当前范围内暂无带日期的月度支出记录。</p>`
      : `<div class="bars-row">${monthRows.slice(-10).map((m) => `
          <div class="bar-col">
            <span class="bar-num sensitive">${esc(formatMoneyShort(displayCur, m.amount_text))}</span>
            <div class="bar-fill" style="height:${Math.max(8, Math.round((m.cents / maxMonth) * 86))}px"></div>
            <span class="bar-lbl">${esc(m.month)}</span>
          </div>
        `).join("")}</div>`;

    const totalAcc = accRows.reduce((s, r) => s + (r.cents || 0), 0) || 1;
    const allocSegs = accRows.map((row, idx) => `<div class="alloc-seg" style="width:${Math.max(4, Math.round((row.cents / totalAcc) * 100))}%;background:${palette[(idx + 1) % palette.length]}"></div>`).join("");
    const accLegend = accRows.map((row, idx) => `
      <div class="legend-row" tabindex="0" role="button" data-jump-acc="${esc(row.name)}">
        <div class="legend-l"><span class="swatch" style="background:${palette[(idx + 1) % palette.length]}"></span><span class="sensitive">${esc(row.name)}（${row.count} 笔）</span></div>
        <strong class="sensitive num">${esc(approxPrefix(scopedHasForeign))}${esc(formatMoneyShort(displayCur, row.amount_text))} · ${Math.round((row.cents / totalAcc) * 100)}%</strong>
      </div>
    `).join("");

    const portfolioHtml = vendorRows.length === 0 ? "" : `
      <div class="folio-card pad-24">
        <h3 class="folio-h3">按商家排行（${esc(displayCur)}）</h3>
        <p class="folio-p" style="margin-top:2px">点击商家卡片，可筛选该商家的所有记录</p>
        <div class="vendor-grid">
          ${vendorRows.map((vp) => {
            const brand = brandStyleFor(vp.vendor);
            const km = ASSET_KIND_META[vp.asset_kind] || ASSET_KIND_META.general;
            const drift = vp.price_drift;
            const badge = drift
              ? `<span class="micro-pill ${drift.direction === "up" ? "rose" : "green"}">${drift.direction === "up" ? `+${Math.abs(drift.pct_change)}%` : `-${Math.abs(drift.pct_change)}%`}</span>`
              : `<span class="micro-pill ${km.pill}">${esc(km.label)}</span>`;
            const spark = buildMiniSparkline(vp.history || [], drift?.direction === "up" ? "var(--rose)" : "var(--blue)", vp.latest_date);
            return `
              <div class="vendor-tile" tabindex="0" role="button" data-jump-vendor="${esc(vp.vendor)}">
                <div class="vt-head">
                  <div class="vt-id">
                    <div class="brand-badge brand-badge-sm" style="background:${brand.bg}">${esc(brand.mark)}</div>
                    <div style="min-width:0">
                      <div class="vt-name">${esc(vp.vendor)}</div>
                      <div class="vt-sub sensitive">${vp.bill_count} 笔${vp.accounts.length ? ` · ${esc(vp.accounts.join(" / "))}` : ""}</div>
                    </div>
                  </div>
                  ${badge}
                </div>
                <div class="vt-foot">
                  <div>
                    <div style="font-size:11px;color:var(--ink-3)">累计支出</div>
                    <div class="vt-ltv sensitive">${renderEditorialMoney(displayCur, vp.total_text, false)}</div>
                  </div>
                  ${spark}
                </div>
              </div>
            `;
          }).join("")}
        </div>
      </div>
    `;

    // 取消订阅试算：消费活跃订阅计划，按未来 12 个月阶段现金流精确计算，并自动剔除已取消/已暂停项
    const simSubs = activeSubGroups.filter((g) => (g.forward12mCents || 0) > 0);
    const saveByCur = {};
    const cutList = [];
    let simAnyForeign = false;
    const simRows = simSubs.map((g) => {
      const sub = g.sub;
      const it = g.latest;
      const ann = it?.annotation || {};
      const itemCur = g.currency || "CNY";
      const yrCents = g.forward12mCents || 0;
      const simId = g.subscriptionId || it.source_id;
      const isCut = state.simCutIds.has(simId);
      if (isUnified && itemCur !== displayCur) simAnyForeign = true;
      const vendorName = sub?.vendor || ann.vendor || it.display_name;
      const accLbl = sub?.account_label || ann.account_label || "";
      const planLbl = sub?.plan_name || ann.plan_name || "";
      const cycLbl = formatCycleLabel(sub?.billing_cycle || ann.billing_cycle, sub?.cadence_unit, sub?.cadence_count);
      const yrEquiv = isUnified && itemCur !== displayCur ? formatNormalizedEquiv(itemCur, centsToText(yrCents), displayCur) : "";

      let scheduleDesc = `${formatMoneyShort(itemCur, g.amount?.amount_text || "0.00")} / ${cycLbl}`;
      if (sub?.current_phase && sub?.next_phase && (sub.current_phase.phase_kind === "promo" || sub.current_phase.phase_kind === "trial")) {
        const trans = sub.phase_transition_date ? sub.phase_transition_date.slice(5).replace("-", "/") : "";
        scheduleDesc = `${formatMoneyShort(sub.current_phase.currency || itemCur, sub.current_phase.amount_text)} → ${trans ? `${trans} 起 ` : ""}${formatMoneyShort(sub.next_phase.currency || itemCur, sub.next_phase.amount_text)}/${cycLbl}`;
      }
      const shareTag = sub && typeof sub.personal_share_ratio === "number" && sub.personal_share_ratio < 0.999
        ? ` · 个人 ${Math.round(sub.personal_share_ratio * 100)}%`
        : "";
      const subTag = [accLbl, planLbl].filter(Boolean).join(" · ");

      if (isCut) {
        saveByCur[itemCur] = (saveByCur[itemCur] || 0) + yrCents;
        cutList.push(`${vendorName}${accLbl ? ` [${accLbl}]` : ""}（${scheduleDesc}，未来 12 月 ${formatMoney(itemCur, centsToText(yrCents))}）`);
      }
      return `
        <div class="sim-row ${isCut ? "cut" : ""}">
          <div style="min-width:0">
            <div class="sim-title" style="font-weight:700;font-size:13.5px">${esc(vendorName)}</div>
            <div style="font-size:12px;color:var(--ink-3)" class="sensitive num">${esc(scheduleDesc)} · 未来 12 月 ${esc(formatMoneyShort(itemCur, centsToText(yrCents)))}${yrEquiv ? `（${esc(yrEquiv)}）` : ""}${esc(shareTag)}${subTag ? ` · ${esc(subTag)}` : ""}</div>
          </div>
          <label class="ios-switch"><input type="checkbox" aria-label="试算取消 ${esc(vendorName)}" data-sim-sid="${esc(simId)}" data-sim-cur="${esc(itemCur)}" ${isCut ? "checked" : ""}><span class="ios-slider"></span></label>
        </div>
      `;
    }).join("");

    const saveEntries = Object.entries(saveByCur).filter(([, c]) => c > 0);
    const normSave = sumNormalizedEntries(saveEntries, displayCur);
    const simFigureHtml = `<div class="sim-figure sensitive">未来 12 月预计少花 ${normSave.foreignConverted ? "≈ " : ""}<span data-countup="sim-${esc(displayCur)}" data-cur="${esc(displayCur)}" data-code="1" data-cents="${normSave.totalCents}">${renderEditorialMoney(displayCur, centsToText(normSave.totalCents), true)}</span></div>`;
    const simNoteParts = [];
    if (cutList.length > 0) {
      simNoteParts.push(`折合每月少花 ${normSave.foreignConverted ? "≈ " : ""}${formatMoneyShort(displayCur, centsToText(Math.round(normSave.totalCents / 12)))}（已选 ${cutList.length} 项）`);
      if (normSave.foreignConverted) {
        simNoteParts.push(`原币种：${saveEntries.map(([c, v]) => formatMoney(c, centsToText(v))).join(" + ")}`);
      }
    } else {
      simNoteParts.push("勾选右侧在订订阅，按真实阶段价格算算未来 12 个月能少花多少");
    }
    const simFxNote = simAnyForeign && isUnified ? `<div style="font-size:11.5px;color:var(--ink-3)">${esc(fxDisclosureCopy())}</div>` : "";

    const curSelectOpts = [
      `<option value="ALL" ${isUnified ? "selected" : ""}>全部币种（折合 ${esc(baseCur)}）</option>`,
      ...curList.map((c) => `<option value="${esc(c)}" ${state.insightsCurrency === c ? "selected" : ""}>仅 ${esc(c)} · ${esc(CURRENCY_NAMES[c] || c)}</option>`),
    ].join("");

    pane.innerHTML = `
      <div class="insights-stack">
        <div class="ins-toolbar">
          <div class="ins-toolbar-left">
            <div class="seg-pill compact" role="tablist" aria-label="统计资产范围">
              <button type="button" class="seg-btn ${scope === "subscription" ? "active" : ""}" data-ins-scope="subscription">周期订阅</button>
              <button type="button" class="seg-btn ${scope === "all" ? "active" : ""}" data-ins-scope="all">全部资产</button>
              <button type="button" class="seg-btn ${scope === "one_time" ? "active" : ""}" data-ins-scope="one_time">买断与硬件</button>
              <button type="button" class="seg-btn ${scope === "reimbursable" ? "active" : ""}" data-ins-scope="reimbursable">报销</button>
            </div>
            ${scope !== "reimbursable" ? `
              <label class="check-row compact">
                <input id="chk-ins-excl-reimb" type="checkbox" ${state.insightsExcludeReimbursed ? "checked" : ""}>
                <span>排除已报销</span>
              </label>
            ` : ""}
          </div>
          <div class="ins-toolbar-right">
            <select id="ins-cur-select" class="ghost-select" aria-label="统计币种口径">${curSelectOpts}</select>
            <button type="button" class="fx-rate-btn" data-open-fx title="设置主币种与本地离线汇率">${ICO.fx} 汇率</button>
          </div>
        </div>

        ${kpiHtml}

        <div class="insights-top-grid">
          <div class="folio-card pad-24">
            <h3 class="folio-h3">分类占比（${esc(displayCur)}）</h3>
            <div class="donut-wrap">
              <div class="donut-box">
                <svg viewBox="0 0 170 170" width="170" height="170">${slicesSvg}</svg>
                <div class="donut-center">
                  <div id="donut-center-label" class="donut-center-k">${esc(displayCur)} 总额</div>
                  <div id="donut-center-val" class="donut-center-v sensitive">${esc(formatMoneyShort(displayCur, centsToText(scopedTotalCents)))}</div>
                </div>
              </div>
              <div class="legend-list">${legendHtml}</div>
            </div>
          </div>

          <div class="folio-card pad-24">
            <h3 class="folio-h3">月度支出与账号分布（${esc(displayCur)}）</h3>
            ${barsHtml}
            ${accRows.length ? `<div class="alloc-bar">${allocSegs}</div><div class="legend-list">${accLegend}</div>` : ""}
          </div>
        </div>

        ${portfolioHtml}

        <div class="sim-studio">
          <div class="sim-side">
            <div class="sim-scope-row">
              <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap">
                <h3 class="folio-h3" style="margin:0">取消订阅试算</h3>
                <span class="micro-pill slate">仅试算，不修改账本</span>
              </div>
            </div>
            ${simFigureHtml}
            <div class="folio-p sensitive">${esc(simNoteParts.join(" · "))}</div>
            ${simFxNote}
            <div class="btn-row" style="margin-top:4px">
              <button type="button" id="btn-sim-copy" class="btn btn-ink btn-sm" ${cutList.length === 0 ? "disabled" : ""}>复制清单 (${cutList.length})</button>
              <button type="button" id="btn-sim-reset" class="btn btn-soft btn-sm" ${cutList.length === 0 ? "disabled" : ""}>重置</button>
            </div>
          </div>
          <div>
            ${simSubs.length ? `<div class="sim-grid">${simRows}</div>` : `<p class="folio-p">当前没有在订周期订阅可供试算。</p>`}
          </div>
        </div>
      </div>
    `;

    runCountUps(pane);
    assignStagger(pane);
    bindFxQuickControls(pane);

    pane.querySelectorAll("[data-ins-scope]").forEach((b) => b.addEventListener("click", () => {
      const nextScope = b.getAttribute("data-ins-scope");
      if (!nextScope || nextScope === state.insightsScope) return;
      state.insightsScope = nextScope;
      renderInsightsPane(ws);
      persistVaultPreferences({ insights_default_scope: nextScope }, { silent: true }).catch(() => {});
    }));
    $("chk-ins-excl-reimb")?.addEventListener("change", (e) => {
      state.insightsExcludeReimbursed = e.target.checked;
      renderInsightsPane(ws);
    });
    $("ins-cur-select")?.addEventListener("change", (e) => {
      state.insightsCurrency = e.target.value || "ALL";
      renderInsightsPane(ws);
    });

    const slices = [...pane.querySelectorAll("[data-cat-slice]")];
    const catLegends = [...pane.querySelectorAll("[data-jump-cat]")];
    const highlightCat = (catName) => {
      slices.forEach((s) => {
        const hit = s.getAttribute("data-cat-slice") === catName;
        s.classList.toggle("is-hover", Boolean(catName && hit));
        s.classList.toggle("dimmed", Boolean(catName && !hit));
        if (hit) {
          $("donut-center-label").textContent = `${catName} · ${s.getAttribute("data-cat-pct")}%`;
          $("donut-center-val").textContent = formatMoneyShort(displayCur, s.getAttribute("data-cat-amt"));
        }
      });
      catLegends.forEach((r) => r.classList.toggle("is-hover", Boolean(catName && r.getAttribute("data-jump-cat") === catName)));
      if (!catName) {
        $("donut-center-label").textContent = `${displayCur} 总额`;
        $("donut-center-val").textContent = formatMoneyShort(displayCur, centsToText(scopedTotalCents));
      }
    };
    slices.forEach((c) => {
      c.addEventListener("mouseenter", () => highlightCat(c.getAttribute("data-cat-slice")));
      c.addEventListener("mouseleave", () => highlightCat(""));
      c.addEventListener("click", () => {
        state.categoryFilter = c.getAttribute("data-cat-slice");
        state.currencyFilter = isUnified ? "" : displayCur;
        navigateTo("assets", scope === "subscription" ? "subscription" : "all");
      });
    });
    catLegends.forEach((r) => {
      const jump = () => {
        state.categoryFilter = r.getAttribute("data-jump-cat");
        state.currencyFilter = isUnified ? "" : displayCur;
        navigateTo("assets", scope === "subscription" ? "subscription" : "all");
      };
      r.addEventListener("mouseenter", () => highlightCat(r.getAttribute("data-jump-cat")));
      r.addEventListener("mouseleave", () => highlightCat(""));
      r.addEventListener("click", jump);
      r.addEventListener("keydown", (e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); jump(); } });
    });
    pane.querySelectorAll("[data-jump-acc]").forEach((r) => {
      const jump = () => {
        const a = r.getAttribute("data-jump-acc");
        state.accountFilter = a === "未分组" ? UNGROUPED_ACCOUNT : a;
        syncAccountDropdown(ws);
        navigateTo("assets", "all");
      };
      r.addEventListener("click", jump);
      r.addEventListener("keydown", (e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); jump(); } });
    });
    pane.querySelectorAll("[data-jump-vendor]").forEach((t) => {
      const jump = () => {
        const v = t.getAttribute("data-jump-vendor") || "";
        state.searchQuery = v;
        if ($("search-box")) $("search-box").value = v;
        navigateTo("assets", "all");
      };
      t.addEventListener("click", jump);
      t.addEventListener("keydown", (e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); jump(); } });
    });
    pane.querySelectorAll("[data-sim-sid]").forEach((chk) => chk.addEventListener("change", () => {
      const sid = chk.getAttribute("data-sim-sid");
      const simCur = chk.getAttribute("data-sim-cur") || displayCur;
      if (chk.checked) {
        state.simCutIds.add(sid);
        burstFrom(chk.closest(".ios-switch"), { count: 12, shape: "coin", spread: 1.6, symbol: coinSymbol(simCur) });
      } else state.simCutIds.delete(sid);
      renderInsightsPane(ws);
    }));
    if ($("btn-sim-reset")) $("btn-sim-reset").addEventListener("click", () => { state.simCutIds.clear(); renderInsightsPane(ws); });
    if ($("btn-sim-copy")) $("btn-sim-copy").addEventListener("click", async () => {
      const exactLine = saveEntries.map(([c, v]) => formatMoney(c, centsToText(v))).join(" + ");
      const normLine = normSave.foreignConverted
        ? `\n主币种约合少花：≈ ${formatMoney(displayCur, centsToText(normSave.totalCents))}（${fxDisclosureCopy()}）`
        : "";
      const text = `【SubVault 待取消订阅清单】\n未来 12 个月预计少花：${exactLine}${normLine}\n` + cutList.map((n, i) => `${i + 1}. ${n}`).join("\n");
      try { await navigator.clipboard.writeText(text); showToast("已复制清单", "ok"); }
      catch (_) { downloadTextFile("subvault-cancel-plan.txt", text); }
    });
  }

  // --- View D: Light-Table Triage ---
  async function deleteSourcesBatch(sourceIds) {
    const cleanIds = [...new Set((sourceIds || []).filter(Boolean))];
    if (!cleanIds.length) return;
    const snap = await api("POST", "/api/sources/delete", { source_ids: cleanIds, today: localTodayStr() });
    const removedSet = new Set(cleanIds);
    for (const id of removedSet) {
      state.triageSkippedIds.delete(id);
      state.triageSelectedIds.delete(id);
      state.secondarySelectedIds.delete(id);
    }
    state.triageBatchConfirm = false;
    state.secondaryBatchConfirm = false;
    state.triageLastCheckedIdx = -1;
    state.secondaryLastCheckedIdx = -1;
    if (state.selectedSourceId && removedSet.has(state.selectedSourceId)) {
      closeDrawer();
    }
    state.workspace = snap;
    renderWorkspace();
    const removed = Number(snap.removed_count ?? cleanIds.length);
    showToast(removed === 1 ? "已删除该文件" : `已删除 ${removed} 份记录及原件`, "ok");
  }

  function getAllTriageItems(ws) {
    return (ws.items || []).filter((i) => {
      const f = i.status_flags || {};
      const conflicts = getConflictFlags(i);
      return Boolean(f.needs_manual_entry || conflicts.hasAnyConflict);
    });
  }

  function getTriageQueue(ws) {
    return getAllTriageItems(ws).filter((i) => !state.triageSkippedIds.has(i.source_id));
  }

  function renderTriagePane(ws) {
    const pane = $("pane-triage");
    const allPending = getAllTriageItems(ws);
    const queue = getTriageQueue(ws);
    if (allPending.length === 0) {
      state.triageBatchMode = false;
      state.triageSelectedIds.clear();
      state.triageBatchConfirm = false;
      state.triageLastCheckedIdx = -1;
    }

    if (state.triageBatchMode && allPending.length > 0) {
      if (state.activeNav === "triage") markScene(`triage|batch|${allPending.length}`);
      const validIds = new Set(allPending.map((i) => i.source_id));
      for (const id of [...state.triageSelectedIds]) {
        if (!validIds.has(id)) state.triageSelectedIds.delete(id);
      }
      if (state.triageSelectedIds.size === 0) state.triageBatchConfirm = false;
      const selCount = state.triageSelectedIds.size;
      const nonBillPending = allPending.filter((it) => it.non_bill_likely);
      const allSelected = selCount === allPending.length;

      const rowsHtml = allPending.map((it, idx) => {
        const ann = it.annotation || {};
        const conflicts = getConflictFlags(it);
        const title = ann.vendor || it.display_name;
        const brand = brandStyleFor(title);
        const reasonText = describeExtractionReason(it);
        const isSkipped = state.triageSkippedIds.has(it.source_id);
        const checked = state.triageSelectedIds.has(it.source_id);
        const meta = [
          it.display_name !== title ? it.display_name : "",
          formatBytes(it.byte_length),
          reasonText || (conflicts.hasAnyConflict ? "检测到多个候选待确认" : "尚未记录金额"),
        ].filter(Boolean).join(" · ");
        return `
          <div class="filing-strip ${checked ? "batch-selected" : ""}" data-tr-batch-sid="${esc(it.source_id)}" data-tr-batch-idx="${idx}" role="checkbox" aria-checked="${checked ? "true" : "false"}" tabindex="0">
            <div class="filing-left">
              <input type="checkbox" class="batch-check" ${checked ? "checked" : ""} aria-label="选择 ${esc(title)}">
              <div class="brand-badge brand-badge-sm" style="background:${brand.bg}">${esc(brand.mark)}</div>
              <div style="min-width:0">
                <div class="filing-title">${esc(title)}</div>
                <div class="filing-meta sensitive">${esc(meta)}</div>
              </div>
            </div>
            <div class="filing-right">
              ${it.non_bill_likely ? `<span class="micro-pill slate">疑似非账单</span>` : ""}
              ${isSkipped ? `<span class="micro-pill slate">已跳过</span>` : ""}
              <span class="micro-pill amber">${conflicts.hasAnyConflict ? "待确认" : "缺少金额"}</span>
              <button type="button" class="btn btn-ghost btn-xs" data-tr-preview-sid="${esc(it.source_id)}">查看</button>
            </div>
          </div>
        `;
      }).join("");

      const confirmHtml = state.triageBatchConfirm && selCount > 0
        ? `
          <div class="delete-confirm triage-top-confirm">
            <span>确定永久删除已选的 ${selCount} 份待处理记录和对应的加密原件吗？此操作不可撤销。</span>
            <div class="btn-row">
              <button type="button" id="btn-tr-batch-cancel" class="btn btn-ghost btn-sm">取消</button>
              <button type="button" id="btn-tr-batch-confirm" class="btn btn-rose btn-sm">确认删除 ${selCount} 份</button>
            </div>
          </div>
        `
        : "";

      pane.innerHTML = `
        <div class="folio-card triage-bar">
          <div style="display:flex;align-items:center;gap:10px;flex-wrap:wrap">
            <span class="micro-pill amber">共 ${allPending.length} 份待处理</span>
            <strong>勾选要清理的文件</strong>
            <span style="font-size:12px;color:var(--ink-3)">已选 ${selCount} 项 · 支持 Shift 连选</span>
          </div>
          <div class="btn-row">
            ${nonBillPending.length > 0 ? `<button type="button" id="btn-tr-batch-nonbill" class="btn btn-soft btn-sm">勾选疑似非账单 (${nonBillPending.length})</button>` : ""}
            <button type="button" id="btn-tr-batch-all" class="btn btn-ghost btn-sm">${allSelected ? "取消全选" : "全选全部"}</button>
            <button type="button" id="btn-tr-batch-delete" class="btn btn-rose btn-sm" ${selCount === 0 ? "disabled" : ""}>删除已选 (${selCount})</button>
            <button type="button" id="btn-tr-batch-exit" class="btn btn-soft btn-sm">返回逐条整理</button>
          </div>
        </div>
        ${confirmHtml}
        <div class="batch-list">${rowsHtml}</div>
      `;

      $("btn-tr-batch-nonbill")?.addEventListener("click", () => {
        nonBillPending.forEach((it) => state.triageSelectedIds.add(it.source_id));
        state.triageBatchConfirm = false;
        renderTriagePane(state.workspace);
      });
      $("btn-tr-batch-all").addEventListener("click", () => {
        if (allSelected) state.triageSelectedIds.clear();
        else allPending.forEach((it) => state.triageSelectedIds.add(it.source_id));
        state.triageBatchConfirm = false;
        renderTriagePane(state.workspace);
      });
      $("btn-tr-batch-exit").addEventListener("click", () => {
        state.triageBatchMode = false;
        state.triageBatchConfirm = false;
        renderTriagePane(state.workspace);
      });
      $("btn-tr-batch-delete").addEventListener("click", () => {
        if (state.triageSelectedIds.size === 0) return;
        state.triageBatchConfirm = true;
        renderTriagePane(state.workspace);
      });
      $("btn-tr-batch-cancel")?.addEventListener("click", () => {
        state.triageBatchConfirm = false;
        renderTriagePane(state.workspace);
      });
      $("btn-tr-batch-confirm")?.addEventListener("click", async () => {
        const ids = [...state.triageSelectedIds];
        if (!ids.length) return;
        const btn = $("btn-tr-batch-confirm");
        btn.disabled = true; btn.textContent = "删除中…";
        try {
          await deleteSourcesBatch(ids);
        } catch (err) {
          showToast(err.message || "批量删除失败", "error");
          btn.disabled = false; btn.textContent = `确认删除 ${ids.length} 份`;
        }
      });
      const toggleRow = (sid, idx, shiftKey) => {
        const wantChecked = !state.triageSelectedIds.has(sid);
        if (shiftKey && state.triageLastCheckedIdx >= 0 && state.triageLastCheckedIdx < allPending.length) {
          const [lo, hi] = [Math.min(state.triageLastCheckedIdx, idx), Math.max(state.triageLastCheckedIdx, idx)];
          for (let k = lo; k <= hi; k += 1) {
            if (wantChecked) state.triageSelectedIds.add(allPending[k].source_id);
            else state.triageSelectedIds.delete(allPending[k].source_id);
          }
        } else {
          if (wantChecked) state.triageSelectedIds.add(sid);
          else state.triageSelectedIds.delete(sid);
        }
        state.triageLastCheckedIdx = idx;
        state.triageBatchConfirm = false;
        renderTriagePane(state.workspace);
      };
      pane.querySelectorAll("[data-tr-preview-sid]").forEach((btn) => {
        btn.addEventListener("click", (e) => {
          e.stopPropagation();
          const found = (state.workspace.items || []).find((i) => i.source_id === btn.getAttribute("data-tr-preview-sid"));
          if (found) openDrawer(found);
        });
      });
      pane.querySelectorAll("[data-tr-batch-sid]").forEach((row) => {
        const sid = row.getAttribute("data-tr-batch-sid");
        const idx = Number(row.getAttribute("data-tr-batch-idx"));
        row.addEventListener("click", (e) => {
          if (e.target.closest("[data-tr-preview-sid]")) return;
          toggleRow(sid, idx, e.shiftKey);
        });
        row.addEventListener("keydown", (e) => {
          if ((e.key === " " || e.key === "Enter") && e.target === row) {
            e.preventDefault();
            toggleRow(sid, idx, e.shiftKey);
          }
        });
      });
      return;
    }

    if (state.activeNav === "triage") markScene(`triage|${queue[0]?.source_id || "done"}`);
    if (!queue.length) {
      const skipped = allPending.length;
      pane.innerHTML = `
        <div class="empty-gallery">
          <div class="empty-emblem twinkle" style="background:var(--green-bg);color:var(--green)">${ICO.sparkle}</div>
          <h3>${skipped > 0 ? "其余待处理项已跳过" : "待处理项已清空"}</h3>
          <p>以后导入扫描件、截图或金额有歧义的账单时，可以在这里对照原件补充信息。</p>
          <div class="btn-row" style="justify-content:center">
            ${skipped > 0 ? `<button type="button" id="btn-reset-skip" class="btn btn-soft btn-sm">重新查看跳过的 ${skipped} 项</button><button type="button" id="btn-triage-batch-from-empty" class="btn btn-ghost btn-sm">批量清理 (${skipped})</button>` : `<button type="button" id="btn-back-assets" class="btn btn-ink btn-sm">返回账本</button>`}
          </div>
        </div>
      `;
      if ($("btn-reset-skip")) $("btn-reset-skip").addEventListener("click", () => { state.triageSkippedIds.clear(); syncTriageBadge(ws); renderTriagePane(ws); });
      if ($("btn-triage-batch-from-empty")) $("btn-triage-batch-from-empty").addEventListener("click", () => { state.triageBatchMode = true; state.triageSelectedIds.clear(); renderTriagePane(ws); });
      if ($("btn-back-assets")) $("btn-back-assets").addEventListener("click", () => navigateTo("assets", "all"));
      return;
    }

    const item = queue[0];
    const ann = item.annotation || {};
    const amtFact = item.amount_fact?.value || null;
    const perFact = item.period_fact?.value || null;
    const conflicts = getConflictFlags(item);
    const amountCands = getAmountCandidates(item);
    const periodCands = getPeriodCandidates(item);
    const reasonText = describeExtractionReason(item);

    const baseMime = (item.media_type || "").split(";")[0].trim().toLowerCase();
    const isImage = IMAGE_PREVIEW_MIMES.has(baseMime);
    const isHeic = baseMime === "image/heic" || baseMime === "image/heif" || /\.(heic|heif)$/i.test(item.display_name || "");
    const isPdf = baseMime === "application/pdf";
    const hasRichPreview = isPdf || isImage || isHeic || baseMime === "text/html" || EMAIL_PREVIEW_MIMES.has(baseMime);
    const previewHtml = hasRichPreview
      ? `<div class="preview-loading" style="padding:24px;text-align:center;color:var(--ink-3);font-size:13px">原件加载中…</div>`
      : `<pre id="triage-text-preview" class="code-sheet" style="margin:0">加载中…</pre>`;

    const supportedCurs = state.bootstrap?.currencies || FX_CURRENCIES;
    const candCur = amountCands.find((c) => c.currency && supportedCurs.includes(c.currency))?.currency || "";
    const defaultCur = (amtFact?.currency && supportedCurs.includes(amtFact.currency))
      ? amtFact.currency
      : (candCur || "CNY");
    const curs = supportedCurs
      .map((c) => `<option value="${esc(c)}" ${c === defaultCur ? "selected" : ""}>${esc(c)} ${esc(CURRENCY_SYMBOLS[c] || "")}</option>`).join("");

    const initialKind = ann.asset_kind || (ann.billing_cycle && ["monthly", "yearly", "quarterly", "weekly"].includes(ann.billing_cycle) ? "subscription" : "general");
    const initialCycle = (ann.billing_cycle && ann.billing_cycle !== "unknown")
      ? ann.billing_cycle
      : (initialKind === "hardware" || initialKind === "license" ? "one_time" : "monthly");
    const initialAcc = ann.account_label || "个人";
    const showPeriodFields = conflicts.hasPeriodConflict || Boolean(perFact?.period_start || perFact?.period_end);

    let conflictWarning = "";
    if (conflicts.hasAmountConflict && conflicts.hasPeriodConflict) {
      conflictWarning = "检测到多个候选金额和服务周期，请对照左侧原件选择或填写。";
    } else if (conflicts.hasAmountConflict) {
      conflictWarning = "检测到多个候选金额，请一键采用下方候选或对照左侧原件填写真实金额。";
    } else if (conflicts.hasPeriodConflict) {
      conflictWarning = "检测到多个候选服务周期，请一键采用下方周期或手动填写服务起止日期。";
    }

    const amountCandHtml = amountCands.length > 0 && (conflicts.hasAmountConflict || !amtFact)
      ? `
        <div class="cand-box">
          <span class="cand-box-lbl">识别到的候选金额（点一下直接填入）</span>
          <div class="cand-chips">
            ${amountCands.map((c, idx) => `
              <button type="button" class="cand-chip" data-tr-pick-amt="${esc(c.amount_text)}" data-tr-pick-cur="${esc(c.currency || defaultCur)}" data-cand-idx="${idx}" title="${esc(c.excerpt || "")}">
                采用 ${esc(formatMoneyShort(c.currency || defaultCur, c.amount_text))}${c.currency ? ` <small>${esc(c.currency)}</small>` : ""}
              </button>
            `).join("")}
          </div>
        </div>
      `
      : "";

    const periodCandHtml = periodCands.length > 0 && conflicts.hasPeriodConflict
      ? `
        <div class="cand-box">
          <span class="cand-box-lbl">识别到的候选服务周期（点一下直接填入）</span>
          <div class="cand-chips">
            ${periodCands.map((p) => `
              <button type="button" class="cand-chip" data-tr-pick-ps="${esc(p.period_start)}" data-tr-pick-pe="${esc(p.period_end)}" title="${esc(p.excerpt || "")}">
                采用 ${esc(p.period_start)} — ${esc(p.period_end)}
              </button>
            `).join("")}
          </div>
        </div>
      `
      : "";

    const previewActions = `
      <div class="btn-row">
        <button type="button" id="btn-triage-redact" class="btn btn-soft btn-sm">脱敏导出</button>
        <button type="button" id="btn-triage-dl-raw" class="btn btn-soft btn-sm">下载原件</button>
        ${hasRichPreview && (!isImage || state.bootstrap?.features?.ocr_available) && !isHeic ? `<button type="button" id="btn-triage-toggle-text" class="btn btn-ghost btn-sm">${isImage ? "查看 OCR 文字" : "查看纯文本"}</button>` : ""}
      </div>
    `;

    pane.innerHTML = `
      <div class="folio-card triage-bar">
        <div style="display:flex;align-items:center;gap:10px;flex-wrap:wrap">
          <span class="micro-pill amber">剩余 ${queue.length} 份</span>
          <strong>${esc(item.display_name)}</strong>
          <span style="font-size:12px;color:var(--ink-3)">填完按 Enter 自动切下一张</span>
        </div>
        <div class="btn-row">
          <button type="button" id="btn-triage-batch-open" class="btn btn-soft btn-sm">批量清理${allPending.length > 1 ? ` (${allPending.length})` : ""}</button>
          <button type="button" id="btn-triage-skip" class="btn btn-ghost btn-sm">暂时跳过</button>
          <button type="button" id="btn-triage-top-delete" class="btn btn-ghost btn-sm" style="color:var(--rose)">删除此条</button>
        </div>
      </div>
      <div id="tr-top-delete-confirm" class="delete-confirm triage-top-confirm hidden">
        <span>确定永久删除「${esc(item.display_name)}」和对应的加密原件吗？</span>
        <div class="btn-row">
          <button type="button" id="btn-tr-top-cancel-delete" class="btn btn-ghost btn-sm">取消</button>
          <button type="button" id="btn-tr-top-confirm-delete" class="btn btn-rose btn-sm">确认删除</button>
        </div>
      </div>
      <div class="triage-split">
        <div class="folio-card pad-24">
          <div class="triage-preview-head">
            <div class="micro-eyebrow">原件预览 · ${formatBytes(item.byte_length)}${isImage ? " · 点击图片可放大" : ""}</div>
            ${previewActions}
          </div>
          <div class="preview-frame ${isImage ? "is-image" : ""}" data-triage-preview style="margin-bottom:0">${previewHtml}</div>
          <pre id="triage-fallback-text" class="code-sheet hidden" style="margin:12px 0 0"></pre>
        </div>
        <div class="folio-card pad-24">
          <div style="display:flex;align-items:center;justify-content:space-between;gap:10px;margin-bottom:14px;flex-wrap:wrap">
            <h3 class="folio-h3" style="margin:0">补充信息</h3>
            <button type="button" id="btn-triage-ai-prefill" class="btn btn-soft btn-xs" title="使用已配置的本机或远程 AI 模型预填表单，并核对原文数字">${ws.ai_config?.enabled ? "AI 辅助预填" : "配置 AI 辅助"}</button>
          </div>
          <div id="triage-ai-banner" class="ai-assist-banner hidden"></div>
          ${conflictWarning ? `<div class="warning-note" style="margin-bottom:12px">${esc(conflictWarning)}</div>` : ""}
          ${reasonText && reasonText !== conflictWarning ? `<div class="triage-reason-note">${esc(reasonText)}</div>` : ""}
          ${amountCandHtml}
          ${periodCandHtml}
          <form id="form-triage" class="form-stack">
            <div class="field">
              <span>资产类型</span>
              <div class="seg-pill kind-seg" role="radiogroup" aria-label="选择资产类型">
                <button type="button" class="seg-btn ${initialKind === "subscription" ? "active" : ""}" data-tr-kind="subscription">周期订阅</button>
                <button type="button" class="seg-btn ${initialKind === "license" ? "active" : ""}" data-tr-kind="license">买断授权</button>
                <button type="button" class="seg-btn ${initialKind === "hardware" ? "active" : ""}" data-tr-kind="hardware">硬件保修</button>
                <button type="button" class="seg-btn ${initialKind === "reimbursable" ? "active" : ""}" data-tr-kind="reimbursable">报销凭证</button>
                <button type="button" class="seg-btn ${initialKind === "general" ? "active" : ""}" data-tr-kind="general">普通账单</button>
              </div>
            </div>
            <div class="grid-2">
              <label class="field"><span>商家 / 服务名</span><input id="tr-vendor" type="text" value="${esc(ann.vendor || "")}" placeholder="如 JetBrains、Apple、电信宽带" required></label>
              <label class="field"><span>套餐 / 型号（可选）</span><input id="tr-plan" type="text" value="${esc(ann.plan_name || "")}" placeholder="如 Pro 会员、2TB、16G+512G"></label>
            </div>
            <div class="grid-2">
              <label class="field"><span>币种</span><select id="tr-currency">${curs}</select></label>
              <label class="field"><span>金额</span><input id="tr-amount" type="text" inputmode="decimal" value="${esc(amtFact?.amount_text || "")}" placeholder="如 98.00（支持直接粘贴 ¥98.00）" required></label>
            </div>
            ${showPeriodFields ? `
              <div class="grid-2">
                <label class="field"><span>服务周期开始${conflicts.hasPeriodConflict ? " *" : ""}</span><input id="tr-period-start" type="date" value="${esc(perFact?.period_start || "")}" ${conflicts.hasPeriodConflict ? "required" : ""}></label>
                <label class="field"><span>服务周期结束${conflicts.hasPeriodConflict ? " *" : ""}</span><input id="tr-period-end" type="date" value="${esc(perFact?.period_end || "")}" ${conflicts.hasPeriodConflict ? "required" : ""}></label>
              </div>
            ` : ""}
            <div class="chip-strip">
              <span class="chip-strip-lbl">周期</span>
              ${["monthly", "yearly", "quarterly", "weekly", "one_time"].map((c) => `<button type="button" class="tap-chip ${initialCycle === c ? "active" : ""}" data-tr-cycle="${c}">${CYCLE_LABELS[c]}</button>`).join("")}
            </div>
            <div class="chip-strip">
              <span class="chip-strip-lbl">账号</span>
              ${["个人", "公司工作", "家庭共享"].map((a) => `<button type="button" class="tap-chip ${initialAcc === a ? "active" : ""}" data-tr-acc="${a}">${a}</button>`).join("")}
            </div>
            <div class="chip-strip">
              <span class="chip-strip-lbl">分类</span>
              ${["AI 工具", "数码硬件", "云存储", "开发工具", "办公效率"].map((k) => `<button type="button" class="tap-chip ${ann.category === k ? "active" : ""}" data-tr-cat="${k}">${k}</button>`).join("")}
            </div>
            <div class="grid-2">
              <label class="field"><span>归属账号</span><input id="tr-account" type="text" value="${esc(initialAcc)}"></label>
              <label class="field"><span>分类</span><input id="tr-category" type="text" list="category-presets" value="${esc(ann.category || "")}"></label>
            </div>
            <div class="grid-2">
              <label class="field"><span>账单日期（可选）</span><input id="tr-date" type="date" value="${esc(ann.bill_date || "")}"></label>
              <label class="field"><span>备注（可选）</span><input id="tr-notes" type="text" value="${esc(ann.notes || "")}" placeholder="如 自动续费提醒、报销单号"></label>
            </div>
            <button id="btn-triage-save" class="btn btn-ink btn-lg btn-block" type="submit">保存并切下一张</button>
            <div class="triage-danger">
              <button type="button" id="btn-tr-ask-delete" class="danger-text-btn">删除此文件…</button>
              <div id="tr-delete-confirm" class="delete-confirm hidden">
                <span>确定永久删除这份原件和记录吗？</span>
                <div class="btn-row">
                  <button type="button" id="btn-tr-cancel-delete" class="btn btn-ghost btn-sm">取消</button>
                  <button type="button" id="btn-tr-confirm-delete" class="btn btn-rose btn-sm">确认删除</button>
                </div>
              </div>
            </div>
          </form>
        </div>
      </div>
    `;

    const targetSid = item.source_id;
    $("btn-triage-redact")?.addEventListener("click", () => {
      openDrawer(item, "redact");
    });
    $("btn-triage-dl-raw").addEventListener("click", () => {
      downloadAuthedFile(`/api/sources/${encodeURIComponent(targetSid)}/raw?download=1`, item.display_name);
    });
    const toggleTextBtn = $("btn-triage-toggle-text");
    if (toggleTextBtn) {
      let textLoaded = false;
      let textVisible = false;
      toggleTextBtn.addEventListener("click", async () => {
        const pre = $("triage-fallback-text");
        textVisible = !textVisible;
        pre.classList.toggle("hidden", !textVisible);
        toggleTextBtn.textContent = textVisible ? "收起纯文本" : "查看纯文本";
        if (textVisible && !textLoaded) {
          pre.textContent = "纯文本加载中…";
          try {
            const res = await api("GET", `/api/sources/${encodeURIComponent(targetSid)}/text`);
            if (getTriageQueue(state.workspace || {})[0]?.source_id === targetSid) {
              pre.textContent = res.text || "（无纯文本预览，可点击「下载原件」查看）";
              textLoaded = true;
            }
          } catch (err) {
            if (getTriageQueue(state.workspace || {})[0]?.source_id === targetSid) {
              pre.textContent = `纯文本加载失败：${err.message || "无法读取"}（请点击「下载原件」查看）`;
            }
          }
        }
      });
    }

    if (hasRichPreview) {
      loadAuthedPreviewInto(pane.querySelector("[data-triage-preview]"), item);
    } else if ($("triage-text-preview")) {
      api("GET", `/api/sources/${encodeURIComponent(targetSid)}/text`)
        .then((res) => {
          const el = $("triage-text-preview");
          const curQueue = getTriageQueue(state.workspace || {});
          if (el && curQueue[0]?.source_id === targetSid) {
            el.textContent = res.text || "（无纯文本预览，可点击上方「下载原件」查看）";
          }
        })
        .catch((err) => {
          const el = $("triage-text-preview");
          const curQueue = getTriageQueue(state.workspace || {});
          if (el && curQueue[0]?.source_id === targetSid) {
            el.textContent = `纯文本加载失败：${err.message || "无法读取"}（可点击上方「下载原件」查看）`;
          }
        });
    }

    let chosenKind = initialKind;
    let chosenCycle = initialCycle;
    const syncCycleUi = (nextCycle) => {
      chosenCycle = nextCycle;
      pane.querySelectorAll("[data-tr-cycle]").forEach((x) => x.classList.toggle("active", x.getAttribute("data-tr-cycle") === chosenCycle));
    };
    pane.querySelectorAll("[data-tr-kind]").forEach((b) => b.addEventListener("click", () => {
      chosenKind = b.getAttribute("data-tr-kind");
      pane.querySelectorAll("[data-tr-kind]").forEach((x) => x.classList.toggle("active", x === b));
      if (chosenKind === "hardware" || chosenKind === "license") syncCycleUi("one_time");
      else if (chosenKind === "subscription" && chosenCycle === "one_time") syncCycleUi("monthly");
    }));
    pane.querySelectorAll("[data-tr-cycle]").forEach((b) => b.addEventListener("click", () => {
      syncCycleUi(b.getAttribute("data-tr-cycle"));
    }));
    pane.querySelectorAll("[data-tr-acc]").forEach((b) => b.addEventListener("click", () => {
      $("tr-account").value = b.getAttribute("data-tr-acc");
      pane.querySelectorAll("[data-tr-acc]").forEach((x) => x.classList.toggle("active", x === b));
    }));
    pane.querySelectorAll("[data-tr-cat]").forEach((b) => b.addEventListener("click", () => {
      $("tr-category").value = b.getAttribute("data-tr-cat");
      pane.querySelectorAll("[data-tr-cat]").forEach((x) => x.classList.toggle("active", x === b));
    }));
    pane.querySelectorAll("[data-tr-pick-amt]").forEach((b) => b.addEventListener("click", () => {
      const pickAmt = b.getAttribute("data-tr-pick-amt") || "";
      const pickCur = b.getAttribute("data-tr-pick-cur") || "";
      if (pickCur && [...$("tr-currency").options].some((o) => o.value === pickCur)) $("tr-currency").value = pickCur;
      $("tr-amount").value = pickAmt;
      pane.querySelectorAll("[data-tr-pick-amt]").forEach((x) => x.classList.toggle("active", x === b));
      $("tr-amount").focus();
    }));
    pane.querySelectorAll("[data-tr-pick-ps]").forEach((b) => b.addEventListener("click", () => {
      const ps = b.getAttribute("data-tr-pick-ps") || "";
      const pe = b.getAttribute("data-tr-pick-pe") || "";
      if ($("tr-period-start")) $("tr-period-start").value = ps;
      if ($("tr-period-end")) $("tr-period-end").value = pe;
      pane.querySelectorAll("[data-tr-pick-ps]").forEach((x) => x.classList.toggle("active", x === b));
    }));

    $("btn-triage-batch-open")?.addEventListener("click", () => {
      state.triageBatchMode = true;
      state.triageSelectedIds.clear();
      state.triageBatchConfirm = false;
      state.triageLastCheckedIdx = -1;
      renderTriagePane(state.workspace);
    });
    $("btn-triage-top-delete")?.addEventListener("click", () => {
      $("tr-top-delete-confirm")?.classList.remove("hidden");
    });
    $("btn-tr-top-cancel-delete")?.addEventListener("click", () => {
      $("tr-top-delete-confirm")?.classList.add("hidden");
    });
    $("btn-tr-top-confirm-delete")?.addEventListener("click", async () => {
      const btn = $("btn-tr-top-confirm-delete");
      btn.disabled = true; btn.textContent = "删除中…";
      try {
        await deleteSourcesBatch([targetSid]);
      } catch (err) {
        showToast(err.message, "error");
        btn.disabled = false; btn.textContent = "确认删除";
      }
    });

    $("btn-tr-ask-delete").addEventListener("click", () => {
      $("btn-tr-ask-delete").classList.add("hidden");
      $("tr-delete-confirm").classList.remove("hidden");
    });
    $("btn-tr-cancel-delete").addEventListener("click", () => {
      $("tr-delete-confirm").classList.add("hidden");
      $("btn-tr-ask-delete").classList.remove("hidden");
    });
    $("btn-tr-confirm-delete").addEventListener("click", async () => {
      const btn = $("btn-tr-confirm-delete");
      btn.disabled = true; btn.textContent = "删除中…";
      try {
        await deleteSourcesBatch([targetSid]);
      } catch (err) {
        showToast(err.message, "error");
        btn.disabled = false; btn.textContent = "确认删除";
      }
    });

    let aiSuggestedPromo = null;
    $("btn-triage-ai-prefill")?.addEventListener("click", async () => {
      if (!state.workspace?.ai_config?.enabled) {
        navigateTo("security");
        $("card-ai-assist")?.scrollIntoView({ behavior: "smooth", block: "center" });
        showToast("请先开启并保存本机或远程 AI 辅助配置", "ok");
        return;
      }
      const btn = $("btn-triage-ai-prefill");
      const banner = $("triage-ai-banner");
      btn.disabled = true; btn.textContent = "AI 识别中…";
      try {
        const res = await api("POST", "/api/sources/ai-extract", { source_id: targetSid });
        const sug = res.suggestion || {};
        const gr = res.grounding || {};
        if (sug.vendor) $("tr-vendor").value = sug.vendor;
        if (sug.plan_name) $("tr-plan").value = sug.plan_name;
        if (sug.asset_kind && ["subscription", "license", "hardware", "reimbursable", "general"].includes(sug.asset_kind)) {
          chosenKind = sug.asset_kind;
          pane.querySelectorAll("[data-tr-kind]").forEach((x) => x.classList.toggle("active", x.getAttribute("data-tr-kind") === chosenKind));
        }
        if (sug.billing_cycle && ["monthly", "yearly", "quarterly", "weekly", "one_time"].includes(sug.billing_cycle)) {
          syncCycleUi(sug.billing_cycle);
        }
        if (sug.currency && [...$("tr-currency").options].some((o) => o.value === sug.currency)) {
          $("tr-currency").value = sug.currency;
        }
        if (sug.amount_text) $("tr-amount").value = sug.amount_text;
        if (sug.account_label) $("tr-account").value = sug.account_label;
        if (sug.category) $("tr-category").value = sug.category;
        if (sug.bill_date) $("tr-date").value = sug.bill_date;

        aiSuggestedPromo = (sug.promo_cycles && sug.regular_amount_text && sug.amount_text && sug.regular_amount_text !== sug.amount_text)
          ? {
              cycles: Number(sug.promo_cycles),
              introAmount: sug.amount_text,
              regularAmount: sug.regular_amount_text,
              currency: sug.currency || $("tr-currency").value || "CNY",
              stepUpDate: sug.step_up_date || null,
            }
          : null;

        const pills = [];
        pills.push(`<span class="micro-pill ${res.is_loopback ? "green" : "slate"}">${res.is_loopback ? "本机模型" : "远程 HTTPS"} · ${esc(res.model || "")}</span>`);
        if (sug.amount_text) {
          pills.push(`<span class="micro-pill ${gr.amount_grounded ? "green" : "amber"}">${gr.amount_grounded ? "金额已核对原文" : "金额未匹配原文"}</span>`);
        }
        if (sug.bill_date) {
          pills.push(`<span class="micro-pill ${gr.date_grounded ? "green" : "amber"}">${gr.date_grounded ? "日期已核对原文" : "日期未匹配原文"}</span>`);
        }
        const warnLines = Array.isArray(gr.warnings) ? gr.warnings : [];
        const promoChkHtml = aiSuggestedPromo
          ? `<label class="check-row" style="margin-top:2px"><input id="tr-ai-apply-promo" type="checkbox" checked><span>同时保存优惠变价：前 ${aiSuggestedPromo.cycles} 期 ${esc(aiSuggestedPromo.currency)} ${esc(aiSuggestedPromo.introAmount)} → ${aiSuggestedPromo.stepUpDate ? `${esc(aiSuggestedPromo.stepUpDate)} 起 ` : ""}${esc(aiSuggestedPromo.currency)} ${esc(aiSuggestedPromo.regularAmount)}</span></label>`
          : "";
        banner.className = `ai-assist-banner${warnLines.length ? " has-warn" : ""}`;
        banner.innerHTML = `
          <div class="ai-assist-pills">${pills.join("")}</div>
          ${sug.evidence_excerpt ? `<div class="ai-assist-excerpt">${esc(sug.evidence_excerpt)}</div>` : ""}
          ${warnLines.map((w) => `<div style="color:var(--amber);font-weight:600">${esc(w)}</div>`).join("")}
          ${promoChkHtml}
          <div style="color:var(--ink-3)">已预填下方表单，请对照左侧原件核对后点击「保存并切下一张」。</div>
        `;
        banner.classList.remove("hidden");
        showToast("AI 已预填表单，请核对后保存", "ok");
      } catch (err) {
        showToast(err.message || "AI 辅助识别失败", "error");
      } finally {
        btn.disabled = false; btn.textContent = "AI 辅助预填";
      }
    });

    $("btn-triage-skip").addEventListener("click", () => { state.triageSkippedIds.add(item.source_id); syncTriageBadge(ws); renderTriagePane(ws); });
    $("form-triage").addEventListener("submit", async (e) => {
      e.preventDefault();
      const cleanedAmt = sanitizeAmountInput($("tr-amount").value);
      $("tr-amount").value = cleanedAmt;
      const ps = $("tr-period-start") ? $("tr-period-start").value.trim() : "";
      const pe = $("tr-period-end") ? $("tr-period-end").value.trim() : "";
      if (conflicts.hasPeriodConflict && (!ps || !pe)) {
        showToast("请填写服务周期开始与结束日期以消除周期冲突", "error");
        ($("tr-period-start") || $("tr-amount")).focus();
        return;
      }
      const btn = $("btn-triage-save");
      btn.disabled = true; btn.textContent = "保存中…";
      try {
        const payload = {
          source_id: item.source_id,
          vendor: $("tr-vendor").value,
          plan_name: $("tr-plan").value,
          asset_kind: chosenKind,
          account_label: $("tr-account").value,
          billing_cycle: chosenCycle,
          currency: $("tr-currency").value,
          amount_text: cleanedAmt,
          category: $("tr-category").value,
          bill_date: $("tr-date").value,
          notes: $("tr-notes").value,
          today: localTodayStr(),
        };
        if (ps && pe) {
          payload.period_start = ps;
          payload.period_end = pe;
        }
        if (aiSuggestedPromo && chosenKind === "subscription" && $("tr-ai-apply-promo")?.checked) {
          const cur = $("tr-currency").value || aiSuggestedPromo.currency;
          const bDate = $("tr-date").value || null;
          payload.phases = [
            {
              phase_kind: cleanedAmt === "0.00" ? "trial" : "promo",
              amount_text: cleanedAmt || aiSuggestedPromo.introAmount,
              currency: cur,
              starts_on: bDate,
              ends_on: aiSuggestedPromo.stepUpDate || null,
              cycle_count: aiSuggestedPromo.cycles,
            },
            {
              phase_kind: "regular",
              amount_text: aiSuggestedPromo.regularAmount,
              currency: cur,
              starts_on: aiSuggestedPromo.stepUpDate || null,
            },
          ];
        }
        const snap = await api("POST", "/api/sources/save", payload);
        state.workspace = snap; renderWorkspace();
        if (getTriageQueue(snap).length === 0) { launchConfetti(); showToast("待整理项全部清空，干得漂亮", "ok"); }
        else showToast("已保存，进入下一项", "ok");
      } catch (err) {
        showToast(err.message, "error"); btn.disabled = false; btn.textContent = "保存并切下一张";
      }
    });
    if (conflicts.hasPeriodConflict && !conflicts.hasAmountConflict && $("tr-period-start")) {
      $("tr-period-start").focus();
    } else {
      $("tr-vendor").focus();
    }
  }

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

  async function updateSubscriptionStatus(subscriptionId, lifecycleStatus, extra = {}) {
    if (!subscriptionId) return;
    try {
      const payload = {
        subscription_id: subscriptionId,
        lifecycle_status: lifecycleStatus,
        today: localTodayStr(),
        ...extra,
      };
      const snap = await api("POST", "/api/subscriptions/status", payload);
      state.workspace = snap;
      state.drawerCancelOpen = false;
      renderWorkspace();
      if (state.selectedSourceId) {
        const ref = (snap.items || []).find((i) => i.source_id === state.selectedSourceId);
        if (ref) renderDrawer(ref);
      }
      const lbl = LIFECYCLE_META[lifecycleStatus]?.label || lifecycleStatus;
      showToast(`已更新订阅状态为「${lbl}」`, "ok");
    } catch (err) {
      showToast(err.message || "更新订阅状态失败", "error");
    }
  }

  // 详情“先读后改”：大号原币种金额、订阅计划与一键生命周期操作、原件与校验结果、同一订阅的历史账单
  function renderDrawerSummary(item) {
    const box = $("dpane-summary");
    const ann = item.annotation || {};
    const amt = item.amount_fact?.value;
    const per = item.period_fact?.value;
    const flags = item.status_flags || {};
    const conflicts = getConflictFlags(item);
    const kind = ann.asset_kind || "general";
    const km = ASSET_KIND_META[kind] || ASSET_KIND_META.general;
    const group = groupOfItem(item.source_id);
    const sub = group?.sub || subscriptionOfItem(item);
    const cycleLbl = kind === "hardware"
      ? "一次购入"
      : kind === "license"
        ? "终身买断"
        : formatCycleLabel(sub?.billing_cycle || ann.billing_cycle, sub?.cadence_unit, sub?.cadence_count);
    const targetCur = effectiveBaseCurrency(state.workspace);
    const equiv = amt?.amount_text ? formatNormalizedEquiv(amt.currency, amt.amount_text, targetCur) : "";

    const chips = [`<span class="micro-pill ${km.pill}">${esc(km.label)}</span>`];
    if (sub && sub.lifecycle_status && LIFECYCLE_META[sub.lifecycle_status]) {
      const lm = LIFECYCLE_META[sub.lifecycle_status];
      chips.push(`<span class="micro-pill ${lm.pill}">${esc(lm.label)}</span>`);
    }
    if (sub && sub.auto_renew === false && sub.lifecycle_status === "active") {
      chips.push(`<span class="micro-pill slate">到期不续</span>`);
    }
    if (item.price_drift) {
      const up = item.price_drift.direction === "up";
      chips.push(`<span class="micro-pill ${up ? "rose" : "green"}">较上期 ${up ? "↑" : "↓"} ${Math.abs(item.price_drift.pct_change)}%</span>`);
    }
    if (item.is_addon_or_prorated) chips.push(`<span class="micro-pill slate">加购 / 折算账单</span>`);
    if (conflicts.hasAmountConflict) chips.push(`<span class="micro-pill amber">金额待确认</span>`);
    if (conflicts.hasPeriodConflict) chips.push(`<span class="micro-pill amber">服务周期待确认</span>`);
    if (flags.needs_manual_entry) chips.push(`<span class="micro-pill amber">缺少金额</span>`);
    if (isActiveCreditWarning(item)) chips.push(`<span class="micro-pill amber">退款 / 未付订单，未计入</span>`);
    const st = reimbStatusOf(item);
    if (st) chips.push(`<span class="micro-pill ${st === "reimbursed" ? "green" : st === "submitted" ? "blue" : "amber"}">报销 · ${esc(REIMBURSE_META[st].label)}</span>`);

    // 阶段定价提醒条
    let planBannerHtml = "";
    if (sub && sub.current_phase && sub.next_phase && (sub.current_phase.phase_kind === "promo" || sub.current_phase.phase_kind === "trial") && sub.lifecycle_status !== "cancelled" && sub.lifecycle_status !== "paused") {
      const curCur = sub.current_phase.currency || sub.upcoming_currency || "CNY";
      const nxtCur = sub.next_phase.currency || curCur;
      const trans = sub.phase_transition_date || "下阶段";
      const stageName = sub.current_phase.phase_kind === "trial" ? "试用期" : "优惠低价期";
      planBannerHtml = `<div class="ds-plan-banner sensitive">当前处于${stageName}（${esc(formatMoneyShort(curCur, sub.current_phase.amount_text))}/${esc(cycleLbl)}），将于 <strong>${esc(trans)}</strong> 起恢复为 <strong>${esc(formatMoneyShort(nxtCur, sub.next_phase.amount_text))}/${esc(cycleLbl)}</strong></div>`;
    }

    // 1-Click 订阅生命周期控制条
    let lifecycleBarHtml = "";
    if (kind === "subscription" && sub?.subscription_id) {
      const curSt = sub.lifecycle_status || "active";
      const isInactive = curSt === "cancelled" || curSt === "paused" || curSt === "cancel_at_period_end";
      const defCancelDate = sub.cancel_effective_date || sub.next_billing_date || per?.period_end || localTodayStr();
      const cancelInlineHtml = state.drawerCancelOpen
        ? `
          <div class="ds-cancel-inline">
            <label style="display:inline-flex;align-items:center;gap:6px">
              <span>服务可用至：</span>
              <input id="ds-cancel-eff-date" type="date" value="${esc(defCancelDate)}">
            </label>
            <button type="button" id="btn-ds-confirm-cancel-end" class="btn btn-ink btn-xs">确认已取消（可用至该日）</button>
            <button type="button" id="btn-ds-confirm-cancel-now" class="btn btn-rose btn-xs">立即标为已停用</button>
            <button type="button" id="btn-ds-abort-cancel" class="btn btn-ghost btn-xs">取消</button>
          </div>
        `
        : "";
      lifecycleBarHtml = `
        <div class="ds-lifecycle-bar">
          <div class="ds-lifecycle-row">
            <span class="ds-lifecycle-lbl">订阅状态：<strong style="color:var(--ink)">${esc(LIFECYCLE_META[curSt]?.label || curSt)}</strong>${curSt === "cancel_at_period_end" && sub.cancel_effective_date ? `（可用至 ${esc(sub.cancel_effective_date)}）` : ""}</span>
            <div class="btn-row">
              ${!isInactive
                ? `<button type="button" id="btn-ds-ask-cancel" class="btn btn-soft btn-xs">标记已取消续费</button>
                   <button type="button" id="btn-ds-pause" class="btn btn-ghost btn-xs">暂停</button>`
                : `<button type="button" id="btn-ds-resume" class="btn btn-ink btn-xs">恢复在订</button>
                   ${curSt === "cancel_at_period_end" ? `<button type="button" id="btn-ds-stop-now" class="btn btn-ghost btn-xs">标为已停用</button>` : ""}`}
            </div>
          </div>
          ${cancelInlineHtml}
        </div>
      `;
    }

    const prov = extractCsvProvenance(item);
    const parentCsv = prov ? (state.workspace?.items || []).find((i) => i.source_id === prov.parent_source_id) : null;

    const rows = [];
    const add = (k, v, sensitive) => { if (v) rows.push(`<dt>${k}</dt><dd class="${sensitive ? "sensitive" : ""}">${v}</dd>`); };
    add("账号", esc(sub?.account_label || ann.account_label), true);
    add("分类", esc(sub?.category || ann.category));
    add("账单日期", esc(ann.bill_date));
    if (per?.period_start) add("发票覆盖期", `${esc(per.period_start)} — ${esc(per.period_end)}`);
    if (sub) {
      add("续费方式", sub.auto_renew === false ? "到期不续" : "自动续费");
      if (sub.next_billing_date && sub.lifecycle_status !== "cancelled" && sub.lifecycle_status !== "paused") {
        const dLeft = typeof sub.days_until_next === "number" ? sub.days_until_next : localCalendarDaysDiff(sub.next_billing_date);
        const nxtAmt = sub.upcoming_amount_text && sub.upcoming_currency ? ` · ${formatMoneyShort(sub.upcoming_currency, sub.upcoming_amount_text)}` : "";
        add("下次扣费", `${esc(sub.next_billing_date)}（${esc(relDayLabel(dLeft))}）${esc(nxtAmt)}`, true);
      }
      if (sub.forward_12m_cents > 0 && sub.upcoming_currency) {
        const norm12 = formatNormalizedEquiv(sub.upcoming_currency, centsToText(sub.forward_12m_cents), targetCur);
        add("未来 12 月", `${esc(formatMoney(sub.upcoming_currency, centsToText(sub.forward_12m_cents)))}${norm12 ? `（${esc(norm12)}）` : ""}`, true);
      }
      if (typeof sub.personal_share_ratio === "number" && sub.personal_share_ratio > 0 && sub.personal_share_ratio < 0.999) {
        add("个人分摊", `${Math.round(sub.personal_share_ratio * 100)}%`);
      }
      if (sub.commitment_end_date) add("锁定期至", esc(sub.commitment_end_date));
    } else {
      if (group?.renewal && !group.renewal.stale && !group.renewal.inactive) add("周期参考", `${esc(group.renewal.date)} · ${relDayLabel(group.renewal.daysLeft)}`);
      if (group?.renewal?.stale) add("账单状态", `最近账单期至 ${esc(group.renewal.last)}（未录新账单，待核实）`);
    }
    if (kind === "hardware") {
      const w = warrantyInfo(ann.bill_date, ann.warranty_end);
      if (w) add("保修", `${esc(ann.warranty_end)} · ${esc(w.statusLabel)}`);
      const cpd = amt ? costPerDayInfo(ann.bill_date, amt.currency, amt.amount_text) : null;
      if (cpd) add("日均成本", `${esc(cpd.perDayText)} · 已用 ${cpd.daysUsed} 天`, true);
    }
    add("授权范围", esc(ann.license_scope));
    if (ann.license_key) add("密钥", `<span class="ds-key">${esc(maskLicenseKey(ann.license_key))}</span> <button type="button" class="copy-key-pill" data-ds-copy-key>${ICO.copy} 复制</button>`, true);
    if (item.mail_account_label) {
      add("来源邮箱", `<span class="micro-pill blue">${ICO.mail} ${esc(item.mail_account_label)}</span>`, true);
    }
    if (parentCsv) {
      add("来源流水", `<button type="button" class="ds-prov-link" data-ds-open-sid="${esc(parentCsv.source_id)}">${esc(parentCsv.annotation?.vendor || parentCsv.display_name)}${prov.row_number != null ? ` · 第 ${prov.row_number} 行` : ""}</button>`);
    }
    add("备注", esc(sub?.notes || ann.notes));
    add("原件", `${esc(item.display_name)} · ${formatBytes(item.byte_length)}`);

    const baseMime = (item.media_type || "").split(";")[0].trim().toLowerCase();
    const isImg = IMAGE_PREVIEW_MIMES.has(baseMime);
    const isHeic = baseMime === "image/heic" || baseMime === "image/heif" || /\.(heic|heif)$/i.test(item.display_name || "");
    const hasRichPreview = baseMime === "application/pdf" || isImg || isHeic || baseMime === "text/html" || EMAIL_PREVIEW_MIMES.has(baseMime);
    const preview = hasRichPreview
      ? `<div class="preview-loading" style="padding:24px;text-align:center;color:var(--ink-3);font-size:13px">原件加载中…</div>`
      : `<pre class="ds-text" data-ds-text>加载中…</pre>`;

    const bills = group && group.items.length > 1
      ? `
        <section class="ds-bills">
          <div class="ds-section-title">这个订阅的账单 · ${group.items.length}</div>
          ${group.items.map((it) => {
            const p = it.period_fact?.value;
            const a = it.amount_fact?.value;
            const current = it.source_id === item.source_id;
            return `<button type="button" class="ds-bill ${current ? "current" : ""}" data-ds-open-sid="${esc(it.source_id)}" ${current ? "disabled" : ""}><span>${esc(p?.period_start ? `${p.period_start} — ${p.period_end}` : itemDate(it) || it.display_name)}</span><span class="sensitive num">${esc(a ? formatMoneyShort(a.currency, a.amount_text) : "缺少金额")}</span><span class="ds-bill-file">${current ? "当前" : esc(it.display_name)}</span></button>`;
          }).join("")}
        </section>`
      : "";

    // 仅对真正支持重新解析的导入原件显示「重新识别」（对手动记账/CSV/图片隐藏，避免 HTTP 400）
    const reextractBtn = canReextractItem(item)
      ? `<button type="button" class="btn ${item.outdated_rules ? "btn-soft" : "btn-ghost"} btn-sm" data-ds-reextract title="使用最新本地解析规则重新提取，不影响人工修改">${item.outdated_rules ? "用新规则重新识别" : "重新识别"}</button>`
      : "";

    box.innerHTML = `
      <div class="ds-hero">
        <div class="ds-amount sensitive">${amt?.amount_text ? renderEditorialMoney(amt.currency, amt.amount_text, true) : `<span style="color:var(--ink-3)">缺少金额</span>`}${equiv ? `<span class="ds-equiv num" title="按本地参考汇率折算，原件币种不变">${esc(equiv)}</span>` : ""}</div>
        <div class="ds-cycle">${esc(cycleLbl)}${(sub?.plan_name || ann.plan_name) ? ` · ${esc(sub?.plan_name || ann.plan_name)}` : ""}</div>
        <div class="ds-chips">${chips.join("")}</div>
      </div>
      ${planBannerHtml}
      ${lifecycleBarHtml}
      <div class="ds-grid">
        <dl class="ds-facts">${rows.join("")}</dl>
        <div class="ds-proof">
          <div class="preview-frame ds-preview ${isImg ? "is-image" : ""}" data-ds-preview>${preview}</div>
          <div class="ds-integrity ${item.object_intact !== false ? "ok" : "bad"}">${ICO.shield}<span>${item.object_intact !== false ? "SHA-256 校验一致，原件未改动" : "校验异常，请检查账本"}</span></div>
        </div>
      </div>
      ${bills}
      <div class="ds-actions">
        <button type="button" class="btn btn-ink btn-sm" data-ds-tab="edit">编辑</button>
        <button type="button" class="btn btn-soft btn-sm" data-ds-tab="evidence">原件与校验码</button>
        <button type="button" class="btn btn-ghost btn-sm" data-ds-dl-raw>下载原件</button>
        ${reextractBtn}
      </div>`;

    box.querySelectorAll("[data-ds-tab]").forEach((b) => b.addEventListener("click", () => switchDrawerTab(b.getAttribute("data-ds-tab"))));
    const dlRawBtn = box.querySelector("[data-ds-dl-raw]");
    if (dlRawBtn) dlRawBtn.addEventListener("click", () => downloadAuthedFile(`/api/sources/${encodeURIComponent(item.source_id)}/raw?download=1`, item.display_name));
    const reBtn = box.querySelector("[data-ds-reextract]");
    if (reBtn) reBtn.addEventListener("click", () => reextractSource(item.source_id, reBtn));
    box.querySelectorAll("[data-ds-open-sid]").forEach((b) => b.addEventListener("click", () => {
      const it = (state.workspace?.items || []).find((i) => i.source_id === b.getAttribute("data-ds-open-sid"));
      if (it) openDrawer(it);
    }));
    const keyBtn = box.querySelector("[data-ds-copy-key]");
    if (keyBtn) keyBtn.addEventListener("click", () => {
      const plate = box.querySelector(".ds-key");
      if (plate) scrambleText(plate, maskLicenseKey(ann.license_key), 620);
      copyLicenseKey(ann.vendor || item.display_name, ann.license_key, keyBtn);
    });
    if (sub?.subscription_id) {
      $("btn-ds-ask-cancel")?.addEventListener("click", () => {
        state.drawerCancelOpen = !state.drawerCancelOpen;
        renderDrawerSummary(item);
      });
      $("btn-ds-abort-cancel")?.addEventListener("click", () => {
        state.drawerCancelOpen = false;
        renderDrawerSummary(item);
      });
      $("btn-ds-confirm-cancel-end")?.addEventListener("click", () => {
        const eff = $("ds-cancel-eff-date")?.value || "";
        updateSubscriptionStatus(sub.subscription_id, "cancel_at_period_end", { cancel_effective_date: eff || undefined, auto_renew: false });
      });
      $("btn-ds-confirm-cancel-now")?.addEventListener("click", () => {
        updateSubscriptionStatus(sub.subscription_id, "cancelled", { cancel_effective_date: localTodayStr(), auto_renew: false });
      });
      $("btn-ds-pause")?.addEventListener("click", () => {
        updateSubscriptionStatus(sub.subscription_id, "paused", { auto_renew: false });
      });
      $("btn-ds-stop-now")?.addEventListener("click", () => {
        updateSubscriptionStatus(sub.subscription_id, "cancelled", { cancel_effective_date: localTodayStr(), auto_renew: false });
      });
      $("btn-ds-resume")?.addEventListener("click", () => {
        updateSubscriptionStatus(sub.subscription_id, "active", { auto_renew: true });
      });
    }

    box.dataset.previewLoadedSid = "";
    if (hasRichPreview && state.activeDrawerTab === "summary") {
      box.dataset.previewLoadedSid = item.source_id;
      loadAuthedPreviewInto(box.querySelector("[data-ds-preview]"), item);
    }
    const textBox = box.querySelector("[data-ds-text]");
    if (textBox) {
      const targetSid = item.source_id;
      api("GET", `/api/sources/${encodeURIComponent(targetSid)}/text`)
        .then((res) => { if (state.selectedSourceId === targetSid) textBox.textContent = res.text || "（无纯文本预览）"; })
        .catch(() => { if (state.selectedSourceId === targetSid) textBox.textContent = "（无法预览）"; });
    }
  }

  function syncEditPeriodSummary() {
    const ps = $("ed-period-start")?.value || "";
    const pe = $("ed-period-end")?.value || "";
    const sumEl = $("ed-period-summary");
    const clrBtn = $("btn-ed-clear-period");
    if (sumEl) {
      sumEl.textContent = state.editClearPeriod
        ? "保存后清空"
        : (ps || pe ? `${ps || "?"} — ${pe || "?"}` : "未填写");
    }
    if (clrBtn) clrBtn.classList.toggle("hidden", !(ps || pe));
  }

  function renderEditPhasesList() {
    const box = $("ed-phases-list");
    const prevEl = $("ed-phases-preview");
    if (!box) return;
    const phases = state.editPhases || [];
    if (!phases.length) {
      box.innerHTML = `<div style="font-size:12px;color:var(--ink-3)">当前为固定单价续费；若前几个月低价或有试用期，可点击右上角添加阶段。</div>`;
      if (prevEl) prevEl.classList.add("hidden");
      return;
    }
    box.innerHTML = phases.map((p, idx) => `
      <div class="ed-phase-row" data-phase-idx="${idx}">
        <select data-ph-field="phase_kind" aria-label="阶段类型">
          <option value="promo" ${p.phase_kind === "promo" ? "selected" : ""}>低价促销</option>
          <option value="trial" ${p.phase_kind === "trial" ? "selected" : ""}>免费试用</option>
          <option value="regular" ${p.phase_kind === "regular" ? "selected" : ""}>恢复原价</option>
          <option value="scheduled" ${p.phase_kind === "scheduled" ? "selected" : ""}>计划调价</option>
        </select>
        <input type="text" inputmode="decimal" data-ph-field="amount_text" value="${esc(p.amount_text || "")}" placeholder="金额如 15.00" aria-label="阶段金额">
        <input type="number" min="1" max="120" data-ph-field="cycle_count" value="${esc(p.cycle_count ?? "")}" placeholder="期数" title="维持期数（末阶段留空表示持续）" aria-label="维持期数">
        <input type="date" data-ph-field="ends_on" value="${esc(p.ends_on || "")}" title="该阶段截止日（可选）" aria-label="阶段截止日">
        <button type="button" class="ed-phase-rm" data-ph-rm="${idx}" title="删除阶段" aria-label="删除阶段">×</button>
      </div>
    `).join("");

    box.querySelectorAll("[data-ph-field]").forEach((el) => {
      const sync = () => {
        const idx = Number(el.closest("[data-phase-idx]").getAttribute("data-phase-idx"));
        const field = el.getAttribute("data-ph-field");
        if (!state.editPhases[idx]) return;
        if (field === "cycle_count") {
          const v = Number(el.value);
          state.editPhases[idx].cycle_count = v > 0 ? Math.round(v) : null;
        } else {
          state.editPhases[idx][field] = el.value;
          if (field === "phase_kind" && el.value === "trial" && !state.editPhases[idx].amount_text) {
            state.editPhases[idx].amount_text = "0.00";
            renderEditPhasesList();
            return;
          }
        }
        updateEditPhasesPreview();
      };
      el.addEventListener("input", sync);
      el.addEventListener("change", sync);
    });
    box.querySelectorAll("[data-ph-rm]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const idx = Number(btn.getAttribute("data-ph-rm"));
        state.editPhases.splice(idx, 1);
        renderEditPhasesList();
      });
    });
    updateEditPhasesPreview();
  }

  function updateEditPhasesPreview() {
    const prevEl = $("ed-phases-preview");
    if (!prevEl) return;
    const phases = state.editPhases || [];
    if (phases.length < 2) { prevEl.classList.add("hidden"); return; }
    const cyc = $("ed-cycle")?.value || "monthly";
    const spec = cycleSpecFromBillingCycle(cyc, $("ed-cadence-unit")?.value, $("ed-cadence-count")?.value) || { unit: "month", count: 1 };
    const curSub = subscriptionOfItem(state.selectedSourceId);
    const anchor = curSub?.anchor_date || $("ed-bill-date")?.value || localTodayStr();
    const cur = $("ed-currency")?.value || "CNY";
    const share = Math.max(1, Math.min(100, Number($("ed-share-pct")?.value) || 100)) / 100;
    const est = estimatePhased12Months(spec, anchor, phases, share);
    if (!est) { prevEl.classList.add("hidden"); return; }
    const p0 = phases[0], p1 = phases[1];
    const cycLbl = formatCycleLabel(cyc, spec.unit, spec.count);
    prevEl.textContent = `${PHASE_KIND_LABELS[p0.phase_kind] || "首阶段"} ${formatMoneyShort(cur, sanitizeAmountInput(p0.amount_text) || "0.00")}/${cycLbl}${est.stepDate ? ` → ${est.stepDate} 起` : " → 后续"} ${formatMoneyShort(cur, sanitizeAmountInput(p1.amount_text) || "0.00")}/${cycLbl} · 首年（含首期，共 ${est.chargeCount} 期）合计 ${formatMoneyShort(cur, centsToText(est.totalCents))}`;
    prevEl.classList.remove("hidden");
  }

  function setEditAssetKind(kind, userClicked) {
    state.editKind = kind || "general";
    document.querySelectorAll("[data-ed-kind]").forEach((b) => b.classList.toggle("active", b.getAttribute("data-ed-kind") === state.editKind));
    const curReimb = $("ed-reimburse-status").value || "none";
    $("ed-panel-license").classList.toggle("hidden", state.editKind !== "license");
    $("ed-panel-hardware").classList.toggle("hidden", state.editKind !== "hardware");
    $("ed-panel-reimb").classList.toggle("hidden", state.editKind !== "reimbursable" && curReimb === "none");
    $("ed-panel-subscription")?.classList.toggle("hidden", state.editKind !== "subscription");

    const hasPeriod = Boolean($("ed-period-start").value || $("ed-period-end").value);
    const periodDetails = $("ed-period-details");
    if (periodDetails) {
      periodDetails.classList.toggle("hidden", (state.editKind === "hardware" || state.editKind === "license") && !hasPeriod);
    }

    if (userClicked) {
      if (state.editKind === "hardware" || state.editKind === "license") $("ed-cycle").value = "one_time";
      else if (state.editKind === "subscription" && ["unknown", "one_time"].includes($("ed-cycle").value)) $("ed-cycle").value = "monthly";
      else if (state.editKind === "reimbursable" && $("ed-reimburse-status").value === "none") $("ed-reimburse-status").value = "pending";
      $("ed-custom-cadence")?.classList.toggle("hidden", $("ed-cycle").value !== "custom");
      updateEditHardwareMetrics();
      updateEditPhasesPreview();
    }
  }

  function updateEditHardwareMetrics() {
    const box = $("ed-hardware-metrics");
    if (!box) return;
    if (state.editKind !== "hardware") { box.classList.add("hidden"); return; }
    const buy = $("ed-bill-date").value, wend = $("ed-warranty-end").value, cur = $("ed-currency").value || "CNY", amt = sanitizeAmountInput($("ed-amount").value);
    const pills = [];
    const w = warrantyInfo(buy, wend);
    if (w) pills.push(`<span class="micro-pill ${w.daysLeft <= 60 ? "amber" : "iris"}">${esc(w.statusLabel)}</span>`);
    const cpd = costPerDayInfo(buy, cur, amt);
    if (cpd) pills.push(`<span class="micro-pill slate sensitive num">已用 ${cpd.daysUsed} 天 · 日均 ${esc(cpd.perDayText)}</span>`);
    if (pills.length) { box.innerHTML = pills.join(""); box.classList.remove("hidden"); }
    else box.classList.add("hidden");
  }

  function renderDrawer(item) {
    const ann = item.annotation || {};
    const amtVal = item.amount_fact ? item.amount_fact.value : null;
    const perVal = item.period_fact ? item.period_fact.value : null;
    const title = ann.vendor || item.display_name;
    const brand = brandStyleFor(title);
    const conflicts = getConflictFlags(item);
    const amountCands = getAmountCandidates(item);
    const periodCands = getPeriodCandidates(item);
    const reasonText = describeExtractionReason(item);

    $("drawer-avatar").textContent = brand.mark;
    $("drawer-avatar").style.background = brand.bg;
    $("drawer-title").textContent = title;
    $("drawer-subtitle").textContent = `${item.display_name} · ${formatBytes(item.byte_length)}`;
    $("drawer-stamp").textContent = item.object_intact !== false ? "原件完整" : "校验异常";
    $("drawer-stamp").className = `micro-pill ${item.object_intact !== false ? "green" : "rose"}`;

    const warns = [];
    if (conflicts.hasAmountConflict) warns.push("该文件包含多个不同的金额候选，可点击下方候选或核对原件后保存。");
    if (conflicts.hasPeriodConflict) warns.push("该文件包含多个不同的服务周期，请确认起止日期后保存。");
    if (isActiveCreditWarning(item)) warns.push("疑似退款单或未支付订单，系统未计入花费。");
    if (item.status_flags.needs_manual_entry) warns.push(reasonText || "尚未记录金额（常见于扫描件或截图），补填信息即可。");
    else if (reasonText && !warns.length) warns.push(reasonText);

    const warnBlocks = warns.map((w) => `<div class="warning-note">${esc(w)}</div>`);
    if (conflicts.hasAmountConflict && amountCands.length) {
      warnBlocks.push(`
        <div class="cand-box" style="margin-bottom:0">
          <span class="cand-box-lbl">一键填入候选金额</span>
          <div class="cand-chips">
            ${amountCands.map((c) => `<button type="button" class="cand-chip" data-ed-pick-amt="${esc(c.amount_text)}" data-ed-pick-cur="${esc(c.currency || "CNY")}" title="${esc(c.excerpt || "")}">采用 ${esc(formatMoneyShort(c.currency || "CNY", c.amount_text))}${c.currency ? ` <small>${esc(c.currency)}</small>` : ""}</button>`).join("")}
          </div>
        </div>
      `);
    }
    if (conflicts.hasPeriodConflict && periodCands.length) {
      warnBlocks.push(`
        <div class="cand-box" style="margin-bottom:0">
          <span class="cand-box-lbl">一键填入候选服务周期</span>
          <div class="cand-chips">
            ${periodCands.map((p) => `<button type="button" class="cand-chip" data-ed-pick-ps="${esc(p.period_start)}" data-ed-pick-pe="${esc(p.period_end)}" title="${esc(p.excerpt || "")}">采用 ${esc(p.period_start)} — ${esc(p.period_end)}</button>`).join("")}
          </div>
        </div>
      `);
    }
    const warnContainer = $("drawer-warnings");
    warnContainer.innerHTML = warnBlocks.join("");
    warnContainer.querySelectorAll("[data-ed-pick-amt]").forEach((b) => b.addEventListener("click", () => {
      const cur = b.getAttribute("data-ed-pick-cur") || "";
      if (cur && [...$("ed-currency").options].some((o) => o.value === cur)) $("ed-currency").value = cur;
      $("ed-amount").value = b.getAttribute("data-ed-pick-amt") || "";
      updateEditHardwareMetrics();
    }));
    warnContainer.querySelectorAll("[data-ed-pick-ps]").forEach((b) => b.addEventListener("click", () => {
      $("ed-period-start").value = b.getAttribute("data-ed-pick-ps") || "";
      $("ed-period-end").value = b.getAttribute("data-ed-pick-pe") || "";
      state.editClearPeriod = false;
      const details = $("ed-period-details");
      if (details) { details.classList.remove("hidden"); details.open = true; }
      syncEditPeriodSummary();
    }));

    const sub = subscriptionOfItem(item);
    const fallbackCur = (amtVal && amtVal.currency) || sub?.upcoming_currency || amountCands[0]?.currency || "CNY";
    $("ed-vendor").value = sub?.vendor || ann.vendor || "";
    $("ed-plan").value = sub?.plan_name || ann.plan_name || "";
    $("ed-account").value = sub?.account_label || ann.account_label || "";
    const effectiveCycle = sub?.billing_cycle || ann.billing_cycle || "unknown";
    $("ed-cycle").value = [...$("ed-cycle").options].some((o) => o.value === effectiveCycle) ? effectiveCycle : "unknown";
    if ($("ed-cadence-count")) $("ed-cadence-count").value = String(sub?.cadence_count || 2);
    if ($("ed-cadence-unit")) $("ed-cadence-unit").value = sub?.cadence_unit || "month";
    $("ed-custom-cadence")?.classList.toggle("hidden", $("ed-cycle").value !== "custom");
    if ([...$("ed-currency").options].some((o) => o.value === fallbackCur)) $("ed-currency").value = fallbackCur;
    $("ed-amount").value = (amtVal && amtVal.amount_text) || "";
    $("ed-category").value = sub?.category || ann.category || "";
    $("ed-bill-date").value = ann.bill_date || "";
    $("ed-period-start").value = (perVal && perVal.period_start) || "";
    $("ed-period-end").value = (perVal && perVal.period_end) || "";
    state.editClearPeriod = false;
    $("ed-notes").value = sub?.notes || ann.notes || "";
    $("ed-warranty-end").value = ann.warranty_end || "";
    $("ed-license-key").value = ann.license_key || "";
    $("ed-license-key").type = "password";
    $("btn-ed-toggle-key").textContent = "显示";
    $("ed-license-scope").value = ann.license_scope || "";
    $("ed-reimburse-status").value = ann.reimburse_status || (ann.asset_kind === "reimbursable" ? "pending" : "none");

    // 填充 1B 订阅计划字段
    const subStatus = sub?.lifecycle_status || "active";
    if ($("ed-sub-status")) $("ed-sub-status").value = subStatus;
    if ($("ed-auto-renew")) $("ed-auto-renew").value = sub?.auto_renew === false ? "0" : "1";
    if ($("ed-next-bill-date")) $("ed-next-bill-date").value = sub?.next_billing_date_override || "";
    const nextBillHintEl = $("ed-next-bill-hint");
    if (nextBillHintEl) {
      if (sub?.next_billing_date_override) {
        nextBillHintEl.textContent = `已手动指定下次扣费日（清空可恢复按周期自动推算）`;
      } else if (sub?.next_billing_date) {
        nextBillHintEl.textContent = `当前自动推算：${sub.next_billing_date}（留空则随周期自动更新）`;
      } else {
        nextBillHintEl.textContent = "留空将按付费周期与账单日自动推算";
      }
    }
    if ($("ed-cancel-date")) $("ed-cancel-date").value = sub?.cancel_effective_date || "";
    $("ed-cancel-date-wrap")?.classList.toggle("hidden", !["cancel_at_period_end", "cancelled"].includes(subStatus));
    if ($("ed-share-pct")) $("ed-share-pct").value = String(Math.round((typeof sub?.personal_share_ratio === "number" ? sub.personal_share_ratio : 1) * 100));
    if ($("ed-commit-end")) $("ed-commit-end").value = sub?.commitment_end_date || "";
    if ($("ed-is-addon")) $("ed-is-addon").checked = Boolean(item.is_addon_or_prorated);
    const rawPhases = Array.isArray(sub?.phases) ? sub.phases : [];
    const hasRichPhases = rawPhases.length > 1 || rawPhases.some((p) => p.phase_kind && p.phase_kind !== "regular");
    state.editPhases = hasRichPhases
      ? rawPhases.map((p) => ({
          phase_kind: p.phase_kind || "regular",
          amount_text: p.amount_text || "",
          currency: p.currency || fallbackCur,
          starts_on: p.starts_on || "",
          ends_on: p.ends_on || "",
          cycle_count: p.cycle_count ?? null,
        }))
      : [];
    renderEditPhasesList();

    setEditAssetKind(ann.asset_kind || "general", false);
    const hasPeriod = Boolean($("ed-period-start").value || $("ed-period-end").value);
    const periodDetails = $("ed-period-details");
    if (periodDetails) {
      if (conflicts.hasPeriodConflict) periodDetails.classList.remove("hidden");
      periodDetails.open = Boolean(hasPeriod || conflicts.hasPeriodConflict);
    }
    syncEditPeriodSummary();
    updateEditHardwareMetrics();

    $("evidence-meta").innerHTML = `
      <div><strong>文件名：</strong>${esc(item.display_name)}（${formatBytes(item.byte_length)}）</div>
      <div><strong>SHA-256：</strong><code>${esc(item.content_sha256)}</code></div>
      <div><strong>完整性：</strong>${item.object_intact !== false ? "校验一致，原件未改动" : "校验异常，请检查账本"}</div>
    `;
    $("btn-download-raw").onclick = () => downloadAuthedFile(`/api/sources/${encodeURIComponent(item.source_id)}/raw?download=1`, item.display_name);
    const reextractBtn = $("btn-reextract-source");
    if (reextractBtn) {
      reextractBtn.classList.toggle("hidden", !canReextractItem(item));
      reextractBtn.textContent = item.outdated_rules ? "用新规则重新识别" : "重新识别";
      reextractBtn.onclick = () => reextractSource(item.source_id, reextractBtn);
    }

    $("evidence-occurrences").innerHTML = `
      <div class="micro-eyebrow" style="margin:6px 0 2px">导入记录（共 ${item.occurrence_count} 次）</div>
      ${(item.occurrences || []).map((o) => `<div class="occ-row"><strong>${esc(o.display_name)}</strong> · ${formatTime(o.recorded_at)} <span class="micro-pill ${o.storage_reused ? "slate" : "green"}" style="margin-left:6px">${o.storage_reused ? "防重复用" : "首次入库"}</span></div>`).join("")}
    `;

    if (item.status_flags.is_csv_statement) renderCsvRows(item);
    renderHistoryTimeline(item);
    renderDrawerSummary(item);
  }

  async function loadEvidencePreview(sourceId) {
    const item = (state.workspace?.items || []).find((i) => i.source_id === sourceId);
    if (!item) return;
    const box = $("evidence-preview-box"), textBox = $("evidence-text-box");
    const baseMime = (item.media_type || "").split(";")[0].trim().toLowerCase();
    const isImg = IMAGE_PREVIEW_MIMES.has(baseMime);
    const isHeic = baseMime === "image/heic" || baseMime === "image/heif" || /\.(heic|heif)$/i.test(item.display_name || "");
    const hasRichPreview = baseMime === "application/pdf" || isImg || isHeic || baseMime === "text/html" || EMAIL_PREVIEW_MIMES.has(baseMime);
    box.classList.toggle("is-image", isImg);
    if (hasRichPreview) {
      box.classList.remove("hidden");
      loadAuthedPreviewInto(box, item);
    } else {
      box.classList.add("hidden");
      state.textViewActive = true;
    }
    textBox.classList.toggle("hidden", !state.textViewActive);
    $("btn-toggle-text-view").textContent = state.textViewActive ? "收起纯文本" : "查看纯文本";
    textBox.textContent = "加载中…";
    try {
      const res = await api("GET", `/api/sources/${encodeURIComponent(sourceId)}/text`);
      if (state.selectedSourceId === sourceId) {
        textBox.textContent = res.text || "（无纯文本预览）";
      }
    } catch (err) {
      if (state.selectedSourceId === sourceId) {
        textBox.textContent = `文本加载失败：${err.message}`;
      }
    }
  }

  function renderCsvRows(item) {
    const box = $("csv-rows-container");
    const q = ($("csv-search").value || "").trim().toLowerCase();
    const expenseOnly = $("chk-csv-expense-only").checked;
    const allRows = (item.candidates || []).filter((c) => c.kind === "csv_transaction").map((c) => ({ ...c.value, raw_line: c.excerpt }));

    // Truncation banner inside Drawer CSV tab
    const truncEl = $("csv-drawer-trunc-banner");
    const truncMsg = csvTruncationText(item, allRows.length);
    if (truncEl) {
      truncEl.textContent = truncMsg;
      truncEl.classList.toggle("hidden", !truncMsg);
    }

    // Default currency selector inside Drawer CSV tab when rows lack currency
    const uiState = state.csvUiState.get(item.source_id) || { q: "", expOnly: true, limit: 100, defaultCurrency: "" };
    state.csvUiState.set(item.source_id, uiState);
    const hasUnmarked = allRows.some((r) => !String(r.currency || "").trim());
    const curSel = $("csv-drawer-currency");
    if (curSel) {
      if (hasUnmarked || uiState.defaultCurrency) {
        curSel.innerHTML = renderCsvCurrencyOptionsHtml(uiState.defaultCurrency || "");
        curSel.value = uiState.defaultCurrency || "";
        curSel.classList.remove("hidden");
      } else {
        curSel.classList.add("hidden");
      }
    }

    const rows = allRows.filter((r) => {
      const dMeta = csvRowDirectionMeta(r);
      if (expenseOnly && dMeta.nonExpense) return false;
      if (q && !`${r.merchant || ""} ${r.description || ""} ${r.category || ""} ${r.payment_method || ""} ${r.status || ""} ${r.date || ""} ${r.amount_text || ""}`.toLowerCase().includes(q)) return false;
      return true;
    });
    if (!rows.length) { box.innerHTML = `<p class="folio-p">没有符合条件的流水记录。</p>`; return; }
    const limit = Number(box.dataset.csvLimit || "100");
    const visible = rows.slice(0, limit);
    const moreHtml = rows.length > limit
      ? `<div style="text-align:center;padding-top:8px"><button type="button" class="btn btn-soft btn-sm" id="btn-drawer-csv-more">加载更多（剩余 ${rows.length - limit} 条）</button></div>`
      : "";
    const allVaultItems = state.workspace?.items || [];
    box.innerHTML = visible.map((r, idx) => {
      const match = findCsvMatch(r, allVaultItems, item.source_id, uiState.defaultCurrency);
      const dMeta = csvRowDirectionMeta(r);
      let actHtml = "";
      if (match && match.kind === "exact") {
        actHtml = `<button type="button" class="csv-added-btn" data-csv-open-existing="${esc(match.item.source_id)}">${ICO.check} 已在账本</button>`;
      } else if (dMeta.nonExpense) {
        actHtml = `<span class="micro-pill ${dMeta.pill}">${esc(dMeta.label)} · 不计支出</span>`;
      } else {
        const softHint = match && match.kind === "fuzzy"
          ? `<button type="button" class="csv-soft-link" data-csv-open-existing="${esc(match.item.source_id)}" title="账本中已有同日同商户同金额记录，点击核对">疑似已有</button>`
          : "";
        actHtml = `<span class="csv-soft-row">${softHint}<button type="button" class="btn btn-soft btn-sm" data-csv-promote="${idx}">加入账本</button></span>`;
      }
      const subParts = [r.date, r.description, r.category, r.payment_method, r.status].filter(Boolean);
      return `
        <div class="csv-row">
          <div style="min-width:0">
            <strong>${esc(r.merchant || "未标注商户")} · <span class="sensitive num">${formatCsvAmountHtml(r, uiState.defaultCurrency)}</span></strong>
            <small>${esc(subParts.join(" · "))}</small>
          </div>
          ${actHtml}
        </div>
      `;
    }).join("") + moreHtml;
    box.querySelectorAll("[data-csv-open-existing]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const found = allVaultItems.find((i) => i.source_id === btn.getAttribute("data-csv-open-existing"));
        if (found) openDrawer(found);
      });
    });
    const moreBtn = $("btn-drawer-csv-more");
    if (moreBtn) {
      moreBtn.addEventListener("click", () => {
        box.dataset.csvLimit = String(limit + 150);
        renderCsvRows(item);
      });
    }
    box.querySelectorAll("[data-csv-promote]").forEach((btn) => btn.addEventListener("click", async () => {
      const r = rows[Number(btn.getAttribute("data-csv-promote"))];
      if (!r) return;
      const effectiveCur = String(r.currency || "").trim().toUpperCase() || uiState.defaultCurrency || "";
      if (!effectiveCur) {
        showToast("该流水未标注币种，请先在上方选择默认币种后再加入账本", "error");
        if (curSel && !curSel.classList.contains("hidden")) curSel.focus();
        return;
      }
      btn.disabled = true; btn.textContent = "加入中…";
      try {
        const res = await api("POST", "/api/csv/promote", {
          parent_source_id: item.source_id, row_number: r.row_number, merchant: r.merchant || "", description: r.description || "",
          date: r.date || "", currency: effectiveCur, amount_text: r.amount_text || "", direction: r.direction || "", billing_cycle: "unknown",
          category: r.category || undefined, account_label: r.account_hint || undefined, raw_line: r.raw_line || "",
        });
        showToast(res.storage_reused ? "这条流水已经加过，已跳过重复" : `已将「${r.merchant || "该笔流水"}」加入账本`, "ok");
        await refreshWorkspace();
      } catch (err) { showToast(err.message, "error"); }
      finally { btn.disabled = false; btn.textContent = "加入账本"; }
    }));
  }

  function renderHistoryTimeline(item) {
    const el = $("history-timeline");
    const blocks = [];
    for (const fact of [item.amount_fact, item.period_fact].filter(Boolean)) {
      const decs = fact.decisions || [];
      const lbl = fact.fact_type === "stated_amount_paid" ? "金额" : "服务周期";
      decs.forEach((dec, idx) => {
        const isLast = idx === decs.length - 1;
        const kLbl = { rule_adopt: "自动提取", human_record: "手动补录", human_correct: "人工修正", undo: "撤销变更" }[dec.kind] || dec.kind;
        const val = dec.new_value || {};
        const vTxt = fact.fact_type === "stated_amount_paid"
          ? (val.amount_text ? formatMoney(val.currency || "USD", val.amount_text) : "已清空")
          : (val.period_start ? `${val.period_start} — ${val.period_end}` : "已清空");
        blocks.push(`
          <div class="timeline-row">
            <div>
              <div><strong>${esc(lbl)} · ${esc(kLbl)}</strong> → <span class="sensitive num">${esc(vTxt)}</span></div>
              <div style="font-size:11.5px;color:var(--ink-3)">版本 #${idx + 1} · ${formatTime(dec.recorded_at)}</div>
            </div>
            ${isLast && dec.kind !== "rule_adopt" ? `<button type="button" class="btn btn-soft btn-sm" data-undo-dec="${esc(dec.decision_id)}" data-undo-rev="${fact.revision}">撤销</button>` : ""}
          </div>
        `);
      });
    }
    el.innerHTML = blocks.length ? blocks.join("") : `<p class="folio-p">暂无金额或周期修订记录。</p>`;
    el.querySelectorAll("[data-undo-dec]").forEach((btn) => btn.addEventListener("click", async () => {
      btn.disabled = true;
      try {
        const snap = await api("POST", "/api/facts/undo", { decision_id: btn.getAttribute("data-undo-dec"), expected_revision: Number(btn.getAttribute("data-undo-rev")), today: localTodayStr() });
        state.workspace = snap; renderWorkspace();
        const ref = (snap.items || []).find((i) => i.source_id === state.selectedSourceId);
        if (ref) renderDrawer(ref);
        showToast("已撤销上一步修改", "ok");
      } catch (err) {
        showToast(err.message, "error");
        btn.disabled = false;
      }
    }));
  }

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

  document.addEventListener("DOMContentLoaded", boot);
})();
