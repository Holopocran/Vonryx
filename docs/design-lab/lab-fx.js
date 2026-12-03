(function initVonryxDesignLabFx() {
  // Sempre volta ao topo ao recarregar a página (F5)
  if ("scrollRestoration" in history) history.scrollRestoration = "manual";
  if (!window.location.hash) {
    window.scrollTo(0, 0);
    window.addEventListener("pageshow", () => {
      document.body.classList.remove("lab-leaving-back", "lab-leaving-side");
      if (!window.location.hash) window.scrollTo(0, 0);
    });
  }
  window.addEventListener("beforeunload", () => window.scrollTo(0, 0));

  let isNavigating = false;
  function navigateSide(href, isBack) {
    if (isNavigating || !href) return;
    isNavigating = true;
    try {
      if (isBack) sessionStorage.setItem("vonryx-nav-from", "sub");
      else sessionStorage.removeItem("vonryx-nav-from");
    } catch {}
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) {
      window.location.assign(href);
      return;
    }
    document.body.classList.add(isBack ? "lab-leaving-back" : "lab-leaving-side");
    setTimeout(() => window.location.assign(href), 220);
  }

  // Atalho ESC imediato em capture phase (volta deslizando como página lateral)
  window.addEventListener("keydown", (e) => {
    if (e.key !== "Escape" && e.key !== "Esc" && e.keyCode !== 27) return;
    if (e.defaultPrevented) return;
    const tag = (document.activeElement && document.activeElement.tagName || "").toLowerCase();
    if (tag === "input" || tag === "textarea" || tag === "select") return;
    if (document.querySelector(".lightbox.open")) return;
    const back = document.querySelector("[data-esc-back]");
    if (back && back.href) {
      e.preventDefault();
      navigateSide(back.href, true);
    }
  }, true);

  // Intercepta cliques em links internos da página lateral para transição deslizante
  document.addEventListener("click", (e) => {
    if (e.defaultPrevented || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey || e.button !== 0) return;
    const a = e.target && e.target.closest ? e.target.closest("a[href]") : null;
    if (!a || a.hasAttribute("download") || a.target === "_blank") return;
    const raw = a.getAttribute("href") || "";
    if (!raw || raw.startsWith("#") || /^https?:\/\//i.test(raw) || raw.startsWith("mailto:")) return;
    e.preventDefault();
    const isBack = a.hasAttribute("data-esc-back") || /(^|\/)index\.html($|#|\?)/i.test(raw);
    navigateSide(a.href, isBack);
  });

  const STORAGE_KEY = "vonryx-lab-theme";
  const PAL = {
    "purple-orange": { pri: [168, 85, 247], sec: [255, 122, 24] },
    "crimson-cyan":  { pri: [255, 45, 85],  sec: [34, 211, 238] },
  };

  function getSavedTheme() {
    try {
      const t = localStorage.getItem(STORAGE_KEY);
      return t === "crimson-cyan" ? "crimson-cyan" : "purple-orange";
    } catch {
      return "purple-orange";
    }
  }

  function syncThemeSliders(instant) {
    document.querySelectorAll(".lab-theme-switch, .theme-switch").forEach((sw) => {
      let slider = sw.querySelector(".theme-slider");
      if (!slider) {
        slider = document.createElement("span");
        slider.className = "theme-slider";
        slider.setAttribute("aria-hidden", "true");
        sw.prepend(slider);
      }
      const active = sw.querySelector("button.on") || sw.querySelector("button");
      if (!active) return;
      if (instant) {
        const prevT = slider.style.transition;
        slider.style.transition = "none";
        slider.style.width = `${active.offsetWidth}px`;
        slider.style.transform = `translateX(${active.offsetLeft}px)`;
        void slider.offsetWidth;
        slider.style.transition = prevT;
      } else {
        slider.style.width = `${active.offsetWidth}px`;
        slider.style.transform = `translateX(${active.offsetLeft}px)`;
      }
    });
  }

  function spawnThemeRing(x, y) {
    const ring = document.createElement("div");
    ring.className = "theme-ring";
    ring.style.left = `${x}px`;
    ring.style.top = `${y}px`;
    document.body.appendChild(ring);
    setTimeout(() => ring.remove(), 700);
  }

  function applyLabTheme(t, ev) {
    const theme = t === "crimson-cyan" ? "crimson-cyan" : "purple-orange";
    const prev = document.documentElement.dataset.theme;
    const commit = (instantSlider) => {
      document.documentElement.dataset.theme = theme;
      try { localStorage.setItem(STORAGE_KEY, theme); } catch {}
      document.querySelectorAll("[data-lab-theme]").forEach((b) => {
        b.classList.toggle("on", b.dataset.labTheme === theme);
      });
      syncThemeSliders(!!instantSlider);
      window.dispatchEvent(new CustomEvent("vonryx-theme-change", { detail: { theme } }));
    };
    if (!ev || prev === theme) {
      commit(true);
      return;
    }
    const rect = ev.currentTarget ? ev.currentTarget.getBoundingClientRect() : null;
    const x = ev.clientX || (rect ? rect.left + rect.width / 2 : window.innerWidth / 2);
    const y = ev.clientY || (rect ? rect.top + rect.height / 2 : 36);
    const maxR = Math.hypot(Math.max(x, window.innerWidth - x), Math.max(y, window.innerHeight - y));

    document.documentElement.style.setProperty("--vt-x", `${x}px`);
    document.documentElement.style.setProperty("--vt-y", `${y}px`);
    document.documentElement.style.setProperty("--vt-r", `${maxR}px`);
    spawnThemeRing(x, y);
    window.dispatchEvent(new CustomEvent("vonryx-theme-pulse", { detail: { x, y } }));

    if (document.startViewTransition && !matchMedia("(prefers-reduced-motion: reduce)").matches) {
      document.documentElement.classList.add("vt-switching");
      const vt = document.startViewTransition(() => commit(false));
      vt.finished.finally(() => document.documentElement.classList.remove("vt-switching"));
    } else {
      commit(false);
    }
  }

  window.VonryxLab = {
    applyTheme: applyLabTheme,
    getTheme: () => document.documentElement.dataset.theme || "purple-orange",
    bindFocus(containerSel, itemSel) {
      const container = document.querySelector(containerSel);
      if (!container) return;
      const attach = () => {
        const items = Array.from(container.querySelectorAll(itemSel));
        items.forEach((item) => {
          if (item.dataset.labFocusBound) return;
          item.dataset.labFocusBound = "1";
          item.classList.add("lab-focus-item");
          const glow = document.createElement("span");
          glow.className = "lab-glow";
          glow.setAttribute("aria-hidden", "true");
          item.appendChild(glow);
          item.addEventListener("mouseenter", () => container.classList.add("lab-has-focus"));
          item.addEventListener("mouseleave", () => {
            if (!Array.from(container.querySelectorAll(itemSel)).some((el) => el.matches(":hover"))) {
              container.classList.remove("lab-has-focus");
            }
          });
          item.addEventListener("mousemove", (e) => {
            const r = item.getBoundingClientRect();
            item.style.setProperty("--mx", `${e.clientX - r.left}px`);
            item.style.setProperty("--my", `${e.clientY - r.top}px`);
          });
        });
      };
      attach();
      if (!container.dataset.labObsBound) {
        container.dataset.labObsBound = "1";
        container.addEventListener("mouseleave", () => container.classList.remove("lab-has-focus"));
        new MutationObserver(attach).observe(container, { childList: true });
      }
    },
  };

  function setupBackdrop() {
    if (!document.querySelector(".lab-cyber-grid")) {
      const grid = document.createElement("div");
      grid.className = "lab-cyber-grid";
      grid.setAttribute("aria-hidden", "true");
      document.body.prepend(grid);
    }
    let canvas = document.getElementById("lab-bg-particles");
    if (!canvas) {
      canvas = document.createElement("canvas");
      canvas.id = "lab-bg-particles";
      canvas.setAttribute("aria-hidden", "true");
      document.body.prepend(canvas);
    }
    const ctx = canvas.getContext("2d", { alpha: true, desynchronized: true });
    const initTheme = getSavedTheme();
    applyLabTheme(initTheme);

    let curPri = [...PAL[initTheme].pri];
    let curSec = [...PAL[initTheme].sec];
    let w = 0, h = 0, pts = [], mouse = { x: -999, y: -999 }, lastTs = 0;
    const isTouch = matchMedia("(pointer: coarse)").matches;
    const MAX_D2 = 136 * 136;
    const MAX_M2 = 172 * 172;

    function resize() {
      w = canvas.width = window.innerWidth;
      h = canvas.height = window.innerHeight;
      const count = w <= 768 ? 16 : 32;
      pts = Array.from({ length: count }, () => ({
        x: Math.random() * w, y: Math.random() * h,
        vx: (Math.random() - 0.5) * 26, vy: (Math.random() - 0.5) * 26,
        r: 1.5 + Math.random() * 1.7,
        usePri: Math.random() > 0.38,
      }));
    }
    resize();
    window.addEventListener("resize", resize);
    if (!isTouch) {
      window.addEventListener("mousemove", (e) => { mouse.x = e.clientX; mouse.y = e.clientY; }, { passive: true });
      window.addEventListener("mouseleave", () => { mouse.x = mouse.y = -999; });
    }
    window.addEventListener("vonryx-theme-pulse", (e) => {
      const ox = e.detail?.x ?? w / 2, oy = e.detail?.y ?? 40;
      pts.forEach((p) => {
        const dx = p.x - ox, dy = p.y - oy;
        const dist = Math.max(40, Math.hypot(dx, dy));
        const boost = Math.min(180, 14000 / dist);
        p.vx += (dx / dist) * boost;
        p.vy += (dy / dist) * boost;
      });
    });

    function draw(ts) {
      requestAnimationFrame(draw);
      if (document.hidden) { lastTs = ts; return; }
      const elapsed = ts - lastTs;
      if (elapsed < 15.5) return;
      const dt = Math.min(elapsed, 50) / 1000;
      lastTs = ts;

      const target = PAL[document.documentElement.dataset.theme] || PAL["purple-orange"];
      const lerp = Math.min(1, dt * 6.5);
      for (let k = 0; k < 3; k++) {
        curPri[k] += (target.pri[k] - curPri[k]) * lerp;
        curSec[k] += (target.sec[k] - curSec[k]) * lerp;
      }
      const cPri = `rgb(${curPri[0]|0},${curPri[1]|0},${curPri[2]|0})`;
      const cSec = `rgb(${curSec[0]|0},${curSec[1]|0},${curSec[2]|0})`;
      ctx.clearRect(0, 0, w, h);

      for (let i = 0; i < pts.length; i++) {
        const p = pts[i];
        const spd = Math.hypot(p.vx, p.vy);
        if (spd > 28) { const damp = Math.pow(0.18, dt); p.vx *= damp; p.vy *= damp; }
        p.x += p.vx * dt; p.y += p.vy * dt;
        if (p.x < 0) { p.x = 0; p.vx *= -1; } else if (p.x > w) { p.x = w; p.vx *= -1; }
        if (p.y < 0) { p.y = 0; p.vy *= -1; } else if (p.y > h) { p.y = h; p.vy *= -1; }
        const col = p.usePri ? cPri : cSec;
        ctx.beginPath(); ctx.arc(p.x, p.y, p.r, 0, Math.PI * 2);
        ctx.fillStyle = col; ctx.globalAlpha = 0.62; ctx.fill();

        for (let j = i + 1; j < pts.length; j++) {
          const q = pts[j];
          const dx = p.x - q.x, dy = p.y - q.y, d2 = dx * dx + dy * dy;
          if (d2 < MAX_D2) {
            ctx.beginPath(); ctx.moveTo(p.x, p.y); ctx.lineTo(q.x, q.y);
            ctx.strokeStyle = col; ctx.globalAlpha = (1 - Math.sqrt(d2) / 136) * 0.16; ctx.lineWidth = 0.85; ctx.stroke();
          }
        }
        if (!isTouch && mouse.x > -500) {
          const dx = p.x - mouse.x, dy = p.y - mouse.y, d2 = dx * dx + dy * dy;
          if (d2 < MAX_M2) {
            ctx.beginPath(); ctx.moveTo(p.x, p.y); ctx.lineTo(mouse.x, mouse.y);
            ctx.strokeStyle = cSec; ctx.globalAlpha = (1 - Math.sqrt(d2) / 172) * 0.3; ctx.lineWidth = 1; ctx.stroke();
          }
        }
      }
      ctx.globalAlpha = 1;
    }
    requestAnimationFrame(draw);

    document.querySelectorAll("[data-lab-theme]").forEach((btn) => {
      btn.addEventListener("click", (ev) => applyLabTheme(btn.dataset.labTheme, ev));
    });
    window.addEventListener("resize", () => syncThemeSliders(true), { passive: true });
    if (document.fonts && document.fonts.ready) {
      document.fonts.ready.then(() => syncThemeSliders(true));
    }
    requestAnimationFrame(() => syncThemeSliders(true));
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", setupBackdrop);
  } else {
    setupBackdrop();
  }
})();
