import { api, Diagnosis, fmt, Game, Metrics, Session, ThemeId } from "./api";

type CardStats = {
  avg: number;
  min: number;
  max: number;
  filtered: number[];
};

function roundRect(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  r: number
) {
  ctx.beginPath();
  ctx.moveTo(x + r, y);
  ctx.arcTo(x + w, y, x + w, y + h, r);
  ctx.arcTo(x + w, y + h, x, y + h, r);
  ctx.arcTo(x, y + h, x, y, r);
  ctx.arcTo(x, y, x + w, y, r);
  ctx.closePath();
}

function drawMonolith(ctx: CanvasRenderingContext2D, x: number, y: number, size: number, crimson: boolean) {
  const s = size / 120;
  ctx.save();
  ctx.translate(x, y);
  ctx.scale(s, s);
  const poly = (pts: [number, number][], fill: string) => {
    ctx.beginPath();
    pts.forEach(([px, py], i) => (i === 0 ? ctx.moveTo(px, py) : ctx.lineTo(px, py)));
    ctx.closePath();
    ctx.fillStyle = fill;
    ctx.fill();
  };
  poly([[18, 24], [31, 32], [56, 92], [53, 99]], crimson ? "#343e4c" : "#3a3152");
  poly([[18, 24], [41, 24], [36, 32], [31, 32]], crimson ? "#707e90" : "#776b96");
  poly([[41, 24], [60, 65], [60, 83], [36, 32]], crimson ? "#211218" : "#1d1430");
  poly([[102, 24], [89, 32], [64, 92], [67, 99]], crimson ? "#2a3946" : "#3e2d3b");
  poly([[79, 24], [102, 24], [89, 32], [84, 32]], crimson ? "#3ec4de" : "#df8947");
  poly([[79, 24], [84, 32], [60, 83], [60, 65]], crimson ? "#211218" : "#1d1430");
  poly([[53, 99], [67, 99], [64, 92], [60, 83], [56, 92]], crimson ? "#161b24" : "#1c152e");

  ctx.lineCap = "round";
  ctx.lineJoin = "round";
  ctx.beginPath();
  ctx.moveTo(79, 24);
  ctx.lineTo(102, 24);
  ctx.lineTo(84, 64);
  ctx.strokeStyle = crimson ? "#67e8f9" : "#ff9842";
  ctx.lineWidth = 2.6;
  ctx.stroke();

  ctx.save();
  ctx.shadowColor = crimson ? "#ff2d55" : "#a855f7";
  ctx.shadowBlur = 14;
  ctx.beginPath();
  ctx.moveTo(36, 32);
  ctx.lineTo(60, 83);
  ctx.lineTo(84, 32);
  ctx.strokeStyle = crimson ? "#ff2d55" : "#a855f7";
  ctx.lineWidth = 6.5;
  ctx.stroke();
  ctx.restore();

  ctx.beginPath();
  ctx.moveTo(36, 32);
  ctx.lineTo(60, 83);
  ctx.lineTo(84, 32);
  ctx.strokeStyle = crimson ? "#ffe4e8" : "#e9d5ff";
  ctx.lineWidth = 2.6;
  ctx.stroke();
  ctx.restore();
}

function shortHw(diag: Diagnosis | null): string {
  if (!diag?.hardware) return "Windows PC · Telemetria Real PresentMon";
  const gpu = diag.hardware.gpus?.[0]?.name
    ?.replace(/^AMD\s+/i, "")
    .replace(/^NVIDIA\s+GeForce\s+/i, "")
    .replace(/\(R\)|\(TM\)/gi, "")
    .trim();
  const cpu = diag.hardware.cpu?.name
    ?.replace(/\s+\d+-Core Processor/i, "")
    .replace(/\(R\)|\(TM\)|CPU/gi, "")
    .replace(/\s+/g, " ")
    .trim();
  const ram = diag.hardware.ram?.total_gb ? `${diag.hardware.ram.total_gb} GB RAM` : "";
  return [gpu, cpu, ram].filter(Boolean).join("  ·  ");
}

function computeStats(m: Metrics): CardStats {
  const tl = m.timeline || [];
  const core = tl.length >= 5 ? tl.slice(1, -1) : tl;
  const pos = core.filter((v) => v > 0);
  if (pos.length < 3) {
    const avg = m.gameplay_avg_fps ?? m.avg_fps ?? 0;
    return {
      avg,
      min: m.min_fps ?? (pos.length ? Math.min(...pos) : m.low1_fps),
      max: m.max_fps ?? (pos.length ? Math.max(...pos) : avg),
      filtered: pos,
    };
  }
  const sorted = [...pos].sort((a, b) => a - b);
  const med = sorted[Math.floor(sorted.length / 2)];
  const ceiling = Math.max(med * 1.85, med + 25);
  const floor = med >= 15 ? Math.min(med * 0.25, 8) : 0;
  const inGame = pos.filter((v) => v > floor && v <= ceiling);
  const used = inGame.length >= 3 ? inGame : pos;
  const avg = used.reduce((a, b) => a + b, 0) / used.length;
  return { avg, min: Math.min(...used), max: Math.max(...used), filtered: used };
}

export async function exportFpsShareCard(params: {
  game: Game;
  session: Session;
  compare: Session | null;
  diag: Diagnosis | null;
  theme: ThemeId;
}): Promise<{ copied: boolean; savedPath: string }> {
  const { game, session, compare, diag, theme } = params;
  const crimson = theme === "crimson-cyan";
  const W = 1200;
  const H = 675;
  const canvas = document.createElement("canvas");
  canvas.width = W;
  canvas.height = H;
  const ctx = canvas.getContext("2d");
  if (!ctx) throw new Error("Falha ao inicializar canvas");

  const cBg = crimson ? "#06070c" : "#07050c";
  const cPanel = crimson ? "#0f1420" : "#141022";
  const cLine = crimson ? "#222e46" : "#2a2142";
  const cPri = crimson ? "#ff2d55" : "#a855f7";
  const cSec = crimson ? "#22d3ee" : "#ff7a18";
  const cTxt = crimson ? "#f1f5f9" : "#f2effa";
  const cMut = crimson ? "#8e9cb2" : "#9a91b3";
  const cGrn = "#22c55e";

  // Background + ambient radial glows
  ctx.fillStyle = cBg;
  ctx.fillRect(0, 0, W, H);

  const g1 = ctx.createRadialGradient(180, 90, 20, 180, 90, 520);
  g1.addColorStop(0, crimson ? "rgba(255,45,85,0.22)" : "rgba(168,85,247,0.24)");
  g1.addColorStop(1, "rgba(0,0,0,0)");
  ctx.fillStyle = g1;
  ctx.fillRect(0, 0, W, H);

  const g2 = ctx.createRadialGradient(1040, 560, 20, 1040, 560, 480);
  g2.addColorStop(0, crimson ? "rgba(34,211,238,0.18)" : "rgba(255,122,24,0.18)");
  g2.addColorStop(1, "rgba(0,0,0,0)");
  ctx.fillStyle = g2;
  ctx.fillRect(0, 0, W, H);

  // Subtle grid lines
  ctx.strokeStyle = "rgba(255,255,255,0.025)";
  ctx.lineWidth = 1;
  for (let gx = 48; gx < W; gx += 48) {
    ctx.beginPath();
    ctx.moveTo(gx, 0);
    ctx.lineTo(gx, H);
    ctx.stroke();
  }
  for (let gy = 48; gy < H; gy += 48) {
    ctx.beginPath();
    ctx.moveTo(0, gy);
    ctx.lineTo(W, gy);
    ctx.stroke();
  }

  // Top laser rail
  const laser = ctx.createLinearGradient(0, 0, W, 0);
  laser.addColorStop(0, cPri);
  laser.addColorStop(1, cSec);
  ctx.fillStyle = laser;
  ctx.fillRect(0, 0, W, 5);

  // Brand header
  drawMonolith(ctx, 48, 34, 48, crimson);
  ctx.font = '700 28px "Chakra Petch", "Segoe UI", sans-serif';
  ctx.fillStyle = cTxt;
  ctx.fillText("VON", 108, 68);
  const vonW = ctx.measureText("VON").width;
  ctx.save();
  ctx.shadowColor = cPri;
  ctx.shadowBlur = 16;
  ctx.fillStyle = cPri;
  ctx.fillText("RYX", 108 + vonW, 68);
  ctx.restore();

  // Right top pill (session label / date)
  const pillText = session.label
    ? `${session.label.toUpperCase()}  ·  ${new Date(session.started_at).toLocaleDateString("pt-BR")}`
    : `SESSÃO REAL  ·  ${new Date(session.started_at).toLocaleDateString("pt-BR")}`;
  ctx.font = '700 13px "JetBrains Mono", Consolas, monospace';
  const pw = ctx.measureText(pillText).width + 30;
  roundRect(ctx, W - 48 - pw, 42, pw, 34, 17);
  ctx.fillStyle = crimson ? "rgba(255,45,85,0.14)" : "rgba(168,85,247,0.16)";
  ctx.fill();
  ctx.strokeStyle = cPri;
  ctx.lineWidth = 1.2;
  ctx.stroke();
  ctx.fillStyle = cTxt;
  ctx.fillText(pillText, W - 48 - pw + 15, 64);

  // Game title & hardware subtitle
  ctx.font = '700 40px "Chakra Petch", "Segoe UI", sans-serif';
  ctx.fillStyle = cTxt;
  const maxTitleW = W - 96;
  let title = game.name;
  while (ctx.measureText(title).width > maxTitleW && title.length > 10) {
    title = title.slice(0, -2) + "…";
  }
  ctx.fillText(title, 48, 138);

  ctx.font = '500 16px Inter, "Segoe UI", sans-serif';
  ctx.fillStyle = cMut;
  ctx.fillText(`${game.launcher}  ·  ${shortHw(diag)}`, 48, 168);

  // Metrics & comparison
  const m = session.metrics;
  const gpuOnly = m.avg_fps <= 0 && m.gpu_busy_pct != null;
  const gs = computeStats(m);
  const cmpGs = compare ? computeStats(compare.metrics) : null;
  const dAvg =
    compare && !gpuOnly && cmpGs && cmpGs.avg > 0
      ? ((gs.avg - cmpGs.avg) / cmpGs.avg) * 100
      : null;
  const dLow1 =
    compare && !gpuOnly && compare.metrics.low1_fps > 0
      ? ((m.low1_fps - compare.metrics.low1_fps) / compare.metrics.low1_fps) * 100
      : null;

  const cards = gpuOnly
    ? [
        { k: "USO MÉDIO DE GPU", v: `${fmt(m.gpu_busy_pct ?? 0, 1)}%`, sub: "Modo anti-cheat seguro", col: cSec, delta: null as number | null },
        { k: "USO MÉDIO DE CPU", v: `${fmt(m.cpu_avg_pct ?? 0, 1)}%`, sub: `Gargalo: ${m.bottleneck}`, col: cTxt, delta: null },
        { k: "PICO DE VRAM", v: m.vram_max_gb != null ? `${fmt(m.vram_max_gb, 2)} GB` : "—", sub: "Memória dedicada", col: cPri, delta: null },
        { k: "DURAÇÃO", v: `${fmt(m.duration_s / 60, 1)} min`, sub: `${m.frames} amostras`, col: cGrn, delta: null },
      ]
    : [
        { k: "FPS MÉDIO IN-GAME", v: fmt(gs.avg, 1), sub: compare ? `vs. ${compare.label || "Antes"} (${fmt(cmpGs?.avg ?? 0, 1)})` : "Sem picos de menu/loading", col: cSec, delta: dAvg },
        { k: "1% LOW", v: fmt(m.low1_fps, 1), sub: `0,1% Low: ${fmt(m.low01_fps, 1)} FPS`, col: cTxt, delta: dLow1 },
        { k: "MÍN / MÁX IN-GAME", v: `${fmt(gs.min, 0)} / ${fmt(gs.max, 0)}`, sub: "Faixa real de gameplay", col: cPri, delta: null },
        { k: "FRAMETIME · STUTTERS", v: `${fmt(m.avg_frametime_ms, 1)} ms`, sub: `${m.stutters} stutter(s) · Gargalo ${m.bottleneck}`, col: m.stutters <= 5 ? cGrn : cTxt, delta: null },
      ];

  const cardY = 202;
  const cardH = 148;
  const gap = 18;
  const cardW = (W - 96 - gap * 3) / 4;

  cards.forEach((c, idx) => {
    const cx = 48 + idx * (cardW + gap);
    roundRect(ctx, cx, cardY, cardW, cardH, 16);
    ctx.fillStyle = cPanel;
    ctx.fill();
    ctx.strokeStyle = idx === 0 ? cPri : cLine;
    ctx.lineWidth = idx === 0 ? 1.6 : 1.1;
    ctx.stroke();

    ctx.font = '700 12px "JetBrains Mono", Consolas, monospace';
    ctx.fillStyle = cMut;
    ctx.fillText(c.k, cx + 20, cardY + 34);

    ctx.font = '700 44px "Chakra Petch", "Segoe UI", sans-serif';
    ctx.fillStyle = c.col;
    ctx.fillText(c.v, cx + 20, cardY + 90);

    if (c.delta !== null && Math.abs(c.delta) >= 0.5) {
      const tag = `${c.delta >= 0 ? "+" : ""}${fmt(c.delta, 1)}%`;
      ctx.font = '700 13px "JetBrains Mono", Consolas, monospace';
      const tw = ctx.measureText(tag).width + 16;
      roundRect(ctx, cx + cardW - tw - 16, cardY + 20, tw, 24, 12);
      ctx.fillStyle = c.delta >= 0 ? "rgba(34,197,94,0.18)" : "rgba(239,68,68,0.18)";
      ctx.fill();
      ctx.fillStyle = c.delta >= 0 ? cGrn : "#f87171";
      ctx.fillText(tag, cx + cardW - tw - 8, cardY + 36);
    }

    ctx.font = '500 13px Inter, "Segoe UI", sans-serif';
    ctx.fillStyle = cMut;
    ctx.fillText(c.sub, cx + 20, cardY + 126);
  });

  // Timeline Sparkline Panel
  const chartX = 48;
  const chartY = 374;
  const chartW = W - 96;
  const chartH = 224;
  roundRect(ctx, chartX, chartY, chartW, chartH, 16);
  ctx.fillStyle = cPanel;
  ctx.fill();
  ctx.strokeStyle = cLine;
  ctx.lineWidth = 1.1;
  ctx.stroke();

  ctx.font = '700 12px "JetBrains Mono", Consolas, monospace';
  ctx.fillStyle = cMut;
  ctx.fillText(
    gpuOnly ? "LINHA DO TEMPO — USO DE GPU (%)" : "LINHA DO TEMPO — FPS REAL IN-GAME (SEM MENUS)",
    chartX + 22,
    chartY + 30
  );

  const pts = (!gpuOnly && gs.filtered.length >= 3 ? gs.filtered : m.timeline || []).filter((v) => v > 0);
  if (pts.length >= 2) {
    const padL = 24;
    const padR = 24;
    const padT = 52;
    const padB = 26;
    const iw = chartW - padL - padR;
    const ih = chartH - padT - padB;
    const minV = Math.max(0, Math.min(...pts) * 0.88);
    const maxV = Math.max(minV + 10, Math.max(...pts) * 1.08);

    const coords = pts.map((v, i) => ({
      x: chartX + padL + (i / (pts.length - 1)) * iw,
      y: chartY + padT + ih - ((v - minV) / (maxV - minV)) * ih,
    }));

    // Gradient fill under line
    const areaGrad = ctx.createLinearGradient(0, chartY + padT, 0, chartY + chartH - padB);
    areaGrad.addColorStop(0, crimson ? "rgba(255,45,85,0.34)" : "rgba(168,85,247,0.34)");
    areaGrad.addColorStop(1, "rgba(0,0,0,0)");
    ctx.beginPath();
    ctx.moveTo(coords[0].x, chartY + chartH - padB);
    coords.forEach((p) => ctx.lineTo(p.x, p.y));
    ctx.lineTo(coords[coords.length - 1].x, chartY + chartH - padB);
    ctx.closePath();
    ctx.fillStyle = areaGrad;
    ctx.fill();

    // Glowing stroke
    const lineGrad = ctx.createLinearGradient(chartX + padL, 0, chartX + chartW - padR, 0);
    lineGrad.addColorStop(0, cPri);
    lineGrad.addColorStop(1, cSec);
    ctx.beginPath();
    coords.forEach((p, i) => (i === 0 ? ctx.moveTo(p.x, p.y) : ctx.lineTo(p.x, p.y)));
    ctx.strokeStyle = lineGrad;
    ctx.lineWidth = 3;
    ctx.lineJoin = "round";
    ctx.stroke();

    // Right-side summary badge
    const statSummary = gpuOnly
      ? `Média ${fmt(m.gpu_busy_pct ?? 0, 1)}% GPU`
      : `Mín ${fmt(gs.min, 1)}  ·  Média ${fmt(gs.avg, 1)}  ·  Máx ${fmt(gs.max, 1)} FPS`;
    ctx.font = '700 12px "JetBrains Mono", Consolas, monospace';
    const sw = ctx.measureText(statSummary).width;
    ctx.fillStyle = cSec;
    ctx.fillText(statSummary, chartX + chartW - sw - 22, chartY + 30);
  }

  // Footer
  ctx.font = '600 13px "JetBrains Mono", Consolas, monospace';
  ctx.fillStyle = cMut;
  ctx.fillText("VONRYX · Telemetria Real PresentMon (Zero DLL Injection)", 48, H - 28);
  const footRight = "holopocran.github.io/Vonryx";
  const fw = ctx.measureText(footRight).width;
  ctx.fillStyle = cPri;
  ctx.fillText(footRight, W - 48 - fw, H - 28);

  const blob: Blob = await new Promise((resolve, reject) => {
    canvas.toBlob((b) => (b ? resolve(b) : reject(new Error("Falha ao codificar PNG"))), "image/png");
  });

  let copied = false;
  try {
    if (navigator.clipboard && typeof ClipboardItem !== "undefined") {
      await navigator.clipboard.write([new ClipboardItem({ "image/png": blob })]);
      copied = true;
    }
  } catch {
    copied = false;
  }

  const arrBuf = await blob.arrayBuffer();
  const slug = game.name.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "").slice(0, 32) || "vonryx";
  const stamp = new Date().toISOString().slice(0, 19).replace(/[:T]/g, "-");
  const savedPath = await api.saveShareCard(`vonryx_${slug}_${stamp}.png`, Array.from(new Uint8Array(arrBuf)));

  return { copied, savedPath };
}
