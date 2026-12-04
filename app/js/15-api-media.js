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

