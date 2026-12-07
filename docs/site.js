/* ==========================================================================
   VONRYX Interactive Motion & Navigation Engine (Unslop-compliant)
   - Crisp 1.5px reading progress hairline (no glow)
   - Staggered scroll reveal via IntersectionObserver
   - Restrained cursor-tracking hairline highlight on interactive cards
   - Animated tabular number count-ups
   - Smooth page slide/fade transitions + ESC back to Home
   ========================================================================== */
(function initVonryxSiteFx() {
  const reduced = matchMedia("(prefers-reduced-motion: reduce)").matches;
  const isTouch = matchMedia("(pointer: coarse)").matches;

  // Mobile menu drawer
  const menuBtn = document.getElementById("menu-btn");
  const drawer = document.getElementById("mobile-drawer");
  if (menuBtn && drawer && !menuBtn.dataset.bound) {
    menuBtn.dataset.bound = "1";
    menuBtn.addEventListener("click", () => drawer.classList.toggle("open"));
  }

  // Reading progress hairline (top of viewport, clean 1.5px solid accent)
  let prog = document.getElementById("site-progress");
  if (!prog) {
    const bar = document.createElement("div");
    bar.className = "read-progress";
    bar.setAttribute("aria-hidden", "true");
    prog = document.createElement("div");
    prog.id = "site-progress";
    bar.appendChild(prog);
    document.body.prepend(bar);
  }
  let raf = 0;
  const updateProgress = () => {
    raf = 0;
    const maxS = document.documentElement.scrollHeight - window.innerHeight;
    const r = maxS > 0 ? Math.max(0, Math.min(1, window.scrollY / maxS)) : 0;
    prog.style.transform = `scaleX(${r.toFixed(4)})`;
  };
  window.addEventListener("scroll", () => {
    if (!raf) raf = requestAnimationFrame(updateProgress);
  }, { passive: true });
  window.addEventListener("resize", updateProgress, { passive: true });
  updateProgress();

  // Smooth page enter + exit transitions & ESC back to index.html on subpages
  let leaving = false;
  window.addEventListener("pageshow", () => {
    leaving = false;
    document.body.classList.remove("page-leaving");
    document.body.classList.add("page-entered");
  });
  requestAnimationFrame(() => document.body.classList.add("page-entered"));

  function go(href) {
    if (leaving || !href) return;
    if (reduced) {
      window.location.assign(href);
      return;
    }
    leaving = true;
    document.body.classList.add("page-leaving");
    setTimeout(() => window.location.assign(href), 170);
  }

  document.addEventListener("click", (e) => {
    if (leaving || e.defaultPrevented || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey || e.button !== 0) return;
    const a = e.target && e.target.closest ? e.target.closest("a[href]") : null;
    if (!a || a.hasAttribute("download") || a.target === "_blank") return;
    const raw = a.getAttribute("href") || "";
    if (!raw || raw.startsWith("#") || /^https?:\/\//i.test(raw) || raw.startsWith("mailto:")) return;
    e.preventDefault();
    go(a.href);
  });

  // ESC on subpages returns smoothly to index.html (never hijacks inputs)
  const isHome = /(^|\/)(index\.html)?$/i.test(window.location.pathname) && !/design-lab/i.test(window.location.pathname);
  if (!isHome) {
    window.addEventListener("keydown", (e) => {
      if (e.key !== "Escape" || e.defaultPrevented) return;
      const tag = (document.activeElement?.tagName || "").toLowerCase();
      if (tag === "input" || tag === "textarea" || tag === "select") return;
      const homeLink = document.querySelector('.brand[href$="index.html"]');
      if (homeLink) {
        e.preventDefault();
        go(homeLink.href);
      }
    });
  }

  // Scroll reveal with clean 45ms stagger (max 6 items per wave)
  function bindReveals() {
    const targets = document.querySelectorAll(
      ".reveal, .stat-card, .feat-card, .step-card, .sec-card, .rel-card, .arch-col, .lab-card, .map-callout, .ov-panel, .trust-strip"
    );
    targets.forEach((el, idx) => {
      if (el.dataset.revBound) return;
      el.dataset.revBound = "1";
      el.classList.add("fx-reveal");
      el.style.setProperty("--stagger", `${(idx % 6) * 45}ms`);
    });
    if (reduced || !("IntersectionObserver" in window)) {
      targets.forEach((el) => el.classList.add("in"));
      return;
    }
    const obs = new IntersectionObserver((entries) => {
      entries.forEach((en) => {
        if (en.isIntersecting) {
          en.target.classList.add("in");
          obs.unobserve(en.target);
        }
      });
    }, { threshold: 0.08, rootMargin: "0px 0px -24px 0px" });
    targets.forEach((el) => obs.observe(el));
  }

  // Restrained cursor-tracking surface highlight (matte graphite, zero neon blobs)
  function bindInteractiveCards() {
    if (isTouch || reduced) return;
    const cards = document.querySelectorAll(
      ".stat-card, .feat-card, .step-card, .sec-card, .rel-card, .lab-card, .map-callout"
    );
    cards.forEach((card) => {
      if (card.dataset.sheenBound) return;
      card.dataset.sheenBound = "1";
      card.classList.add("fx-card");
      card.addEventListener("pointermove", (e) => {
        const r = card.getBoundingClientRect();
        card.style.setProperty("--mx", `${(e.clientX - r.left).toFixed(1)}px`);
        card.style.setProperty("--my", `${(e.clientY - r.top).toFixed(1)}px`);
      }, { passive: true });
    });
  }

  // Animated count-up for elements with data-count="123" data-suffix="..."
  function bindCounters() {
    const els = document.querySelectorAll("[data-count]");
    if (!els.length) return;
    const run = (el) => {
      if (el.dataset.counted) return;
      el.dataset.counted = "1";
      const target = Number(el.dataset.count || 0);
      const dec = Number(el.dataset.dec || 0);
      const prefix = el.dataset.prefix || "";
      const suffix = el.dataset.suffix || "";
      const fmt = (v) => prefix + (dec ? v.toFixed(dec).replace(".", ",") : Math.round(v).toLocaleString("pt-BR")) + suffix;
      if (reduced) {
        el.textContent = fmt(target);
        return;
      }
      const t0 = performance.now();
      const dur = 680;
      const step = (now) => {
        const p = Math.min(1, (now - t0) / dur);
        const eased = 1 - Math.pow(1 - p, 3);
        el.textContent = fmt(target * eased);
        if (p < 1) requestAnimationFrame(step);
      };
      requestAnimationFrame(step);
    };
    if (reduced || !("IntersectionObserver" in window)) {
      els.forEach(run);
      return;
    }
    const obs = new IntersectionObserver((entries) => {
      entries.forEach((en) => {
        if (en.isIntersecting) {
          run(en.target);
          obs.unobserve(en.target);
        }
      });
    }, { threshold: 0.25 });
    els.forEach((el) => obs.observe(el));
  }

  function init() {
    bindReveals();
    bindInteractiveCards();
    bindCounters();
  }

  window.VonryxSite = { refresh: init };
  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", init);
  } else {
    init();
  }
})();
