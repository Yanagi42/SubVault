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

