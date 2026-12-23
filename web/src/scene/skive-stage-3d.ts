import {
  ACESFilmicToneMapping,
  AmbientLight,
  BoxGeometry,
  CanvasTexture,
  DirectionalLight,
  Group,
  Mesh,
  MeshPhysicalMaterial,
  MeshStandardMaterial,
  PerspectiveCamera,
  PlaneGeometry,
  PointLight,
  SRGBColorSpace,
  Scene,
  WebGLRenderer,
} from 'three';
import { RoundedBoxGeometry } from 'three/examples/jsm/geometries/RoundedBoxGeometry.js';

export type StageViewMode = 'expanded' | 'collapsed';
export type StageMetricMode = 'left' | 'used';
export type StageThemeMode = 'dark' | 'light';

interface TelemetryEntry {
  id: 'antigravity' | 'claude_code' | 'codex' | 'cursor';
  name: string;
  tier: string;
  windowLabel: string;
  leftPct: number;
  elapsedRatio: number;
  paceWarning: boolean;
  metaText: string;
}

const TELEMETRY_ITEMS: ReadonlyArray<TelemetryEntry> = [
  {
    id: 'antigravity',
    name: 'Antigravity',
    tier: 'Google AI Pro',
    windowLabel: 'Session 5h',
    leftPct: 58,
    elapsedRatio: 0.63,
    paceWarning: true,
    metaText: 'Out 1h 50m · Reset 3h 40m',
  },
  {
    id: 'claude_code',
    name: 'Claude Code',
    tier: 'Max',
    windowLabel: 'Session 5h',
    leftPct: 34,
    elapsedRatio: 0.56,
    paceWarning: true,
    metaText: 'Out 48m · Reset 2h 15m',
  },
  {
    id: 'codex',
    name: 'Codex',
    tier: 'Pro',
    windowLabel: 'Session 5h',
    leftPct: 14,
    elapsedRatio: 0.68,
    paceWarning: true,
    metaText: 'Out 16m · Reset 3h 05m',
  },
  {
    id: 'cursor',
    name: 'Cursor',
    tier: 'Pro',
    windowLabel: 'Weekly',
    leftPct: 82,
    elapsedRatio: 0.32,
    paceWarning: false,
    metaText: 'Reset 4d 11h',
  },
];

interface Palette {
  shellTop: string;
  shellBottom: string;
  cardTop: string;
  cardBottom: string;
  cardBorder: string;
  trackBg: string;
  inkPrimary: string;
  inkSecondary: string;
  inkMuted: string;
  blue: string;
  teal: string;
  green: string;
  orange: string;
  red: string;
  pillBg: string;
  paceTick: string;
}

function getPalette(theme: StageThemeMode): Palette {
  if (theme === 'light') {
    return {
      shellTop: '#f8faff',
      shellBottom: '#e9eef6',
      cardTop: 'rgba(255, 255, 255, 0.92)',
      cardBottom: 'rgba(248, 250, 255, 0.85)',
      cardBorder: 'rgba(29, 29, 31, 0.11)',
      trackBg: 'rgba(29, 29, 31, 0.12)',
      inkPrimary: '#1d1d1f',
      inkSecondary: '#4b515d',
      inkMuted: '#686f7d',
      blue: '#007aff',
      teal: '#00a8ba',
      green: '#28b44a',
      orange: '#d47300',
      red: '#d92c20',
      pillBg: 'rgba(29, 29, 31, 0.08)',
      paceTick: 'rgba(29, 29, 31, 0.72)',
    };
  }

  return {
    shellTop: '#242935',
    shellBottom: '#131721',
    cardTop: 'rgba(255, 255, 255, 0.085)',
    cardBottom: 'rgba(255, 255, 255, 0.04)',
    cardBorder: 'rgba(255, 255, 255, 0.13)',
    trackBg: 'rgba(255, 255, 255, 0.12)',
    inkPrimary: '#f5f5f7',
    inkSecondary: '#b4bac6',
    inkMuted: '#8890a2',
    blue: '#0a84ff',
    teal: '#2ac4d6',
    green: '#30d158',
    orange: '#ff9f0a',
    red: '#ff453a',
    pillBg: 'rgba(255, 255, 255, 0.09)',
    paceTick: 'rgba(255, 255, 255, 0.85)',
  };
}

function getToneColor(usedPct: number, palette: Palette): string {
  if (usedPct >= 85) {
    return palette.red;
  }
  if (usedPct >= 60) {
    return palette.orange;
  }
  return palette.teal;
}

function drawRoundedRect(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  r: number,
): void {
  const radius = Math.min(r, w / 2, h / 2);
  ctx.beginPath();
  ctx.moveTo(x + radius, y);
  ctx.arcTo(x + w, y, x + w, y + h, radius);
  ctx.arcTo(x + w, y + h, x, y + h, radius);
  ctx.arcTo(x, y + h, x, y, radius);
  ctx.arcTo(x, y, x + w, y, radius);
  ctx.closePath();
}

function drawMiniSkiveMark(ctx: CanvasRenderingContext2D, x: number, y: number, color: string): void {
  ctx.save();
  const s = 14 / 64;
  const drawBar = (y0: number, y1: number, xTopRight: number, alpha: number) => {
    ctx.globalAlpha = alpha;
    ctx.fillStyle = color;
    ctx.beginPath();
    ctx.moveTo(x + 13 * s, y + y0 * s);
    ctx.lineTo(x + xTopRight * s, y + y0 * s);
    ctx.lineTo(x + (xTopRight - 0.5 * (y1 - y0)) * s, y + y1 * s);
    ctx.lineTo(x + 13 * s, y + y1 * s);
    ctx.closePath();
    ctx.fill();
  };
  drawBar(10, 22, 57, 1.0);
  drawBar(27, 33, 48.5, 1.0);
  drawBar(38, 44, 43, 0.72);
  drawBar(49, 55, 37.5, 0.4);
  ctx.restore();
}

function drawProviderGlyph(
  ctx: CanvasRenderingContext2D,
  id: TelemetryEntry['id'],
  x: number,
  y: number,
  color: string,
): void {
  ctx.save();
  ctx.strokeStyle = color;
  ctx.fillStyle = color;
  ctx.lineWidth = 1.4;
  ctx.lineCap = 'round';
  ctx.lineJoin = 'round';

  if (id === 'antigravity') {
    ctx.beginPath();
    ctx.moveTo(x + 2, y + 11.5);
    ctx.quadraticCurveTo(x + 6.5, y + 1.5, x + 11, y + 11.5);
    ctx.lineTo(x + 8.8, y + 11.5);
    ctx.quadraticCurveTo(x + 6.5, y + 6.5, x + 4.2, y + 11.5);
    ctx.closePath();
    ctx.fill();
  } else if (id === 'claude_code') {
    const cx = x + 6.5;
    const cy = y + 6.5;
    for (let i = 0; i < 8; i += 1) {
      const a = (i * Math.PI) / 4;
      ctx.beginPath();
      ctx.moveTo(cx + Math.cos(a) * 1.4, cy + Math.sin(a) * 1.4);
      ctx.lineTo(cx + Math.cos(a) * 5, cy + Math.sin(a) * 5);
      ctx.stroke();
    }
  } else if (id === 'codex') {
    ctx.beginPath();
    ctx.arc(x + 6.5, y + 6.5, 4.4, 0, Math.PI * 2);
    ctx.stroke();
    ctx.beginPath();
    ctx.arc(x + 6.5, y + 6.5, 1.8, 0, Math.PI * 2);
    ctx.stroke();
  } else {
    ctx.beginPath();
    ctx.moveTo(x + 6.5, y + 1.6);
    ctx.lineTo(x + 11, y + 4.2);
    ctx.lineTo(x + 11, y + 9);
    ctx.lineTo(x + 6.5, y + 11.4);
    ctx.lineTo(x + 2, y + 9);
    ctx.lineTo(x + 2, y + 4.2);
    ctx.closePath();
    ctx.stroke();
  }
  ctx.restore();
}

function drawExpandedCanvas(
  canvas: HTMLCanvasElement,
  metric: StageMetricMode,
  theme: StageThemeMode,
): void {
  const ctx = canvas.getContext('2d');
  if (!ctx) {
    return;
  }

  const W = 392;
  const H = 256;
  const p = getPalette(theme);

  ctx.save();
  ctx.setTransform(2, 0, 0, 2, 0, 0);
  ctx.clearRect(0, 0, W, H);

  // Subtle background matching Liquid Glass shell
  const bg = ctx.createLinearGradient(0, 0, 0, H);
  bg.addColorStop(0, p.shellTop);
  bg.addColorStop(1, p.shellBottom);
  drawRoundedRect(ctx, 0, 0, W, H, 16);
  ctx.fillStyle = bg;
  ctx.fill();

  // Top Header Row
  drawMiniSkiveMark(ctx, 14, 11, p.teal);
  ctx.fillStyle = p.inkPrimary;
  ctx.font = '600 12px "Geist Variable", "Segoe UI", sans-serif';
  ctx.textBaseline = 'middle';
  ctx.fillText('Skive', 31, 18);

  // Left | Used Segmented Pill
  const segX = 294;
  const segY = 8;
  const segW = 84;
  const segH = 20;
  drawRoundedRect(ctx, segX, segY, segW, segH, 10);
  ctx.fillStyle = p.pillBg;
  ctx.fill();

  const activePillX = metric === 'left' ? segX + 2 : segX + 42;
  drawRoundedRect(ctx, activePillX, segY + 2, 40, segH - 4, 8);
  ctx.fillStyle = p.blue;
  ctx.fill();

  ctx.font = '500 10px "Geist Variable", "Segoe UI", sans-serif';
  ctx.textAlign = 'center';
  ctx.fillStyle = metric === 'left' ? '#ffffff' : p.inkSecondary;
  ctx.fillText('Left', segX + 22, segY + 10.5);
  ctx.fillStyle = metric === 'used' ? '#ffffff' : p.inkSecondary;
  ctx.fillText('Used', segX + 62, segY + 10.5);
  ctx.textAlign = 'left';

  // 2x2 Provider Grid
  const cardW = 180;
  const cardH = 87;
  const startX = 12;
  const startY = 36;
  const gap = 8;

  TELEMETRY_ITEMS.forEach((item, index) => {
    const col = index % 2;
    const row = Math.floor(index / 2);
    const cx = startX + col * (cardW + gap);
    const cy = startY + row * (cardH + gap);

    const cardGrad = ctx.createLinearGradient(0, cy, 0, cy + cardH);
    cardGrad.addColorStop(0, p.cardTop);
    cardGrad.addColorStop(1, p.cardBottom);
    drawRoundedRect(ctx, cx, cy, cardW, cardH, 12);
    ctx.fillStyle = cardGrad;
    ctx.fill();
    ctx.strokeStyle = p.cardBorder;
    ctx.lineWidth = 1;
    ctx.stroke();

    // Provider glyph + title + tier
    drawProviderGlyph(ctx, item.id, cx + 10, cy + 10, p.inkPrimary);
    ctx.fillStyle = p.inkPrimary;
    ctx.font = '600 11.5px "Geist Variable", "Segoe UI", sans-serif';
    ctx.fillText(item.name, cx + 26, cy + 16.5);

    ctx.fillStyle = p.inkMuted;
    ctx.font = '500 9.5px "Geist Variable", "Segoe UI", sans-serif';
    ctx.textAlign = 'right';
    ctx.fillText(item.tier, cx + cardW - 10, cy + 16.5);
    ctx.textAlign = 'left';

    // Window label + tabular quota value
    const usedPct = 100 - item.leftPct;
    const shownPct = metric === 'left' ? item.leftPct : usedPct;
    const suffix = metric === 'left' ? 'left' : 'used';
    const barColor = getToneColor(usedPct, p);

    ctx.fillStyle = p.inkSecondary;
    ctx.font = '500 10px "Geist Variable", "Segoe UI", sans-serif';
    ctx.fillText(item.windowLabel, cx + 10, cy + 37);

    const suffixWidth = ctx.measureText(` ${suffix}`).width;
    ctx.fillStyle = p.inkMuted;
    ctx.font = '500 9.5px "Geist Variable", "Segoe UI", sans-serif';
    ctx.textAlign = 'right';
    ctx.fillText(suffix, cx + cardW - 10, cy + 37.5);

    ctx.fillStyle = usedPct >= 60 ? barColor : p.inkPrimary;
    ctx.font = '600 13px "Geist Mono Variable", "Geist Variable", monospace';
    ctx.fillText(`${shownPct}%`, cx + cardW - 12 - suffixWidth, cy + 37);
    ctx.textAlign = 'left';

    // Capsule Track + Pace Tick
    const trackX = cx + 10;
    const trackY = cy + 49;
    const trackW = cardW - 20;
    const trackH = 5;

    drawRoundedRect(ctx, trackX, trackY, trackW, trackH, 2.5);
    ctx.fillStyle = p.trackBg;
    ctx.fill();

    const fillRatio = Math.max(0.06, shownPct / 100);
    drawRoundedRect(ctx, trackX, trackY, trackW * fillRatio, trackH, 2.5);
    ctx.fillStyle = barColor;
    ctx.fill();

    const tickRatio = metric === 'left' ? 1 - item.elapsedRatio : item.elapsedRatio;
    const tickX = trackX + Math.max(4, Math.min(trackW - 4, trackW * tickRatio));
    ctx.fillStyle = p.paceTick;
    ctx.fillRect(tickX - 1, trackY - 2, 2, trackH + 4);

    // Pace / Reset line
    ctx.font = '500 9.2px "Geist Variable", "Segoe UI", sans-serif';
    if (item.paceWarning) {
      ctx.fillStyle = p.orange;
      ctx.fillText(`Pace · ${item.metaText}`, cx + 10, cy + 69);
    } else {
      ctx.fillStyle = p.inkMuted;
      ctx.fillText(item.metaText, cx + 10, cy + 69);
    }
  });

  // Floating Footer Pill
  drawRoundedRect(ctx, 12, 224, W - 24, 22, 11);
  ctx.fillStyle = p.pillBg;
  ctx.fill();

  ctx.beginPath();
  ctx.arc(24, 235, 3.2, 0, Math.PI * 2);
  ctx.fillStyle = p.green;
  ctx.fill();

  ctx.fillStyle = p.inkSecondary;
  ctx.font = '500 9.5px "Geist Variable", "Segoe UI", sans-serif';
  ctx.fillText('Updated just now · 15 providers ready', 33, 235.5);

  ctx.fillStyle = p.inkMuted;
  ctx.textAlign = 'right';
  ctx.font = '500 9px "Geist Mono Variable", monospace';
  ctx.fillText('R  |  Pin  |  Prefs', W - 22, 235.5);
  ctx.textAlign = 'left';

  ctx.restore();
}

function drawCollapsedCanvas(
  canvas: HTMLCanvasElement,
  metric: StageMetricMode,
  theme: StageThemeMode,
): void {
  const ctx = canvas.getContext('2d');
  if (!ctx) {
    return;
  }

  const W = 290;
  const H = 56;
  const p = getPalette(theme);

  ctx.save();
  ctx.setTransform(2, 0, 0, 2, 0, 0);
  ctx.clearRect(0, 0, W, H);

  drawRoundedRect(ctx, 0, 0, W, H, 14);
  ctx.fillStyle = theme === 'light' ? '#f4f6fa' : '#0b0d12';
  ctx.fill();

  const items = TELEMETRY_ITEMS.slice(0, 3);
  const slotWidth = W / 3;

  items.forEach((item, idx) => {
    const x = idx * slotWidth + 12;
    const usedPct = 100 - item.leftPct;
    const shownPct = metric === 'left' ? item.leftPct : usedPct;
    const color = getToneColor(usedPct, p);

    drawProviderGlyph(ctx, item.id, x, 21, p.inkPrimary);
    ctx.fillStyle = p.inkMuted;
    ctx.font = '500 10px "Geist Variable", sans-serif';
    ctx.textBaseline = 'middle';
    ctx.fillText('5h', x + 17, 28);

    ctx.fillStyle = usedPct >= 60 ? color : p.inkPrimary;
    ctx.font = '600 12.5px "Geist Mono Variable", monospace';
    ctx.fillText(`${shownPct}%`, x + 34, 28);

    if (idx < 2) {
      ctx.beginPath();
      ctx.arc((idx + 1) * slotWidth, 28, 1.5, 0, Math.PI * 2);
      ctx.fillStyle = p.inkMuted;
      ctx.fill();
    }
  });

  ctx.restore();
}

function createFallbackDom(
  container: HTMLElement,
  getState: () => { view: StageViewMode; metric: StageMetricMode; theme: StageThemeMode },
): () => void {
  const render = (): void => {
    const { view, metric, theme } = getState();
    container.replaceChildren();

    const bezel = document.createElement('div');
    bezel.className = 'fallback-bezel';
    const cam = document.createElement('span');
    cam.className = 'fallback-camera';
    bezel.append(cam);

    const panel = document.createElement('div');
    panel.className = 'fallback-panel';
    if (theme === 'light') {
      panel.classList.add('is-light');
    }
    if (view === 'collapsed') {
      panel.classList.add('is-collapsed');
      const row = document.createElement('div');
      row.className = 'fallback-notch-row';
      for (const item of TELEMETRY_ITEMS.slice(0, 3)) {
        const usedPct = 100 - item.leftPct;
        const val = metric === 'left' ? item.leftPct : usedPct;
        const span = document.createElement('span');
        span.textContent = `${item.name.split(' ')[0]} 5h ${val}%`;
        row.append(span);
      }
      panel.append(row);
    } else {
      const grid = document.createElement('div');
      grid.className = 'fallback-grid';
      for (const item of TELEMETRY_ITEMS) {
        const usedPct = 100 - item.leftPct;
        const val = metric === 'left' ? item.leftPct : usedPct;
        const color = usedPct >= 85 ? '#ff453a' : usedPct >= 60 ? '#ff9f0a' : '#2ac4d6';

        const card = document.createElement('div');
        card.className = 'fallback-card';
        const top = document.createElement('div');
        top.className = 'fallback-card-top';
        const name = document.createElement('span');
        name.textContent = item.name;
        const pct = document.createElement('span');
        pct.className = 'fallback-pct';
        pct.style.color = usedPct >= 60 ? color : 'inherit';
        pct.textContent = `${val}% ${metric}`;
        top.append(name, pct);

        const track = document.createElement('div');
        track.className = 'fallback-track';
        const fill = document.createElement('div');
        fill.className = 'fallback-fill';
        fill.style.width = `${Math.max(8, val)}%`;
        fill.style.backgroundColor = color;
        const pace = document.createElement('span');
        pace.className = 'fallback-pace';
        pace.style.left = `${(metric === 'left' ? 1 - item.elapsedRatio : item.elapsedRatio) * 100}%`;
        track.append(fill, pace);

        card.append(top, track);
        grid.append(card);
      }
      panel.append(grid);
    }

    container.append(bezel, panel);
  };

  render();
  return render;
}

export interface StageSyncState {
  view: StageViewMode;
  metric: StageMetricMode;
  theme: StageThemeMode;
}

export interface SkiveStageController {
  setScrollProgress: (progress: number) => void;
  setMetricMode: (metric: StageMetricMode) => void;
  setThemeMode: (theme: StageThemeMode) => void;
  onStateChange: (listener: (state: StageSyncState) => void) => () => void;
  destroy: () => void;
}

export function mountSkiveStage3D(container: HTMLElement): SkiveStageController {
  let viewMode: StageViewMode = 'expanded';
  let metricMode: StageMetricMode = 'left';
  let themeMode: StageThemeMode = 'dark';
  let scrollProgress = 0;

  const shell = document.createElement('div');
  shell.className = 'stage-shell';

  const frame = document.createElement('div');
  frame.className = 'stage-frame';

  const canvas = document.createElement('canvas');
  canvas.className = 'stage-canvas';
  canvas.setAttribute('aria-label', 'Interactive 3D Liquid Glass Skive top-bar notch');

  const fallback = document.createElement('div');
  fallback.className = 'stage-fallback';
  fallback.hidden = true;

  const hud = document.createElement('div');
  hud.className = 'stage-hud';
  const hudLeft = document.createElement('span');
  hudLeft.className = 'stage-hud-pill';
  const liveDot = document.createElement('span');
  liveDot.className = 'stage-live-dot';
  const hudText = document.createElement('span');
  hudText.textContent = 'Move pointer to inspect bevel · Try live notch above · Alt+S';
  hudLeft.append(liveDot, hudText);

  const hudRight = document.createElement('span');
  hudRight.className = 'stage-hud-pill';
  hudRight.textContent = '392 × 256 @2x';
  hud.append(hudLeft, hudRight);

  frame.append(canvas, fallback, hud);

  const controls = document.createElement('div');
  controls.className = 'stage-controls';
  controls.setAttribute('aria-label', '3D notch preview controls');

  const stateListeners = new Set<(state: StageSyncState) => void>();
  const emitStateChange = (): void => {
    const snapshot: StageSyncState = {
      view: viewMode,
      metric: metricMode,
      theme: themeMode,
    };
    for (const listener of stateListeners) {
      listener(snapshot);
    }
  };

  interface SegmentedHandle<T extends string> {
    element: HTMLElement;
    setValue: (value: T) => void;
  }

  const makeSegmented = <T extends string>(
    label: string,
    options: ReadonlyArray<{ id: T; text: string }>,
    initial: T,
    onChange: (value: T) => void,
  ): SegmentedHandle<T> => {
    const group = document.createElement('div');
    group.className = 'pill-group';
    group.setAttribute('role', 'group');
    group.setAttribute('aria-label', label);

    const buttons = new Map<T, HTMLButtonElement>();
    const setValue = (value: T): void => {
      for (const [id, targetBtn] of buttons.entries()) {
        const active = id === value;
        targetBtn.classList.toggle('is-active', active);
        targetBtn.setAttribute('aria-pressed', active ? 'true' : 'false');
      }
    };

    for (const opt of options) {
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = opt.id === initial ? 'pill-btn is-active' : 'pill-btn';
      btn.textContent = opt.text;
      btn.setAttribute('aria-pressed', opt.id === initial ? 'true' : 'false');
      btn.addEventListener('click', () => {
        setValue(opt.id);
        onChange(opt.id);
      });
      buttons.set(opt.id, btn);
      group.append(btn);
    }
    return { element: group, setValue };
  };

  const renderFallback = createFallbackDom(fallback, () => ({
    view: viewMode,
    metric: metricMode,
    theme: themeMode,
  }));

  const prefersStatic =
    typeof window !== 'undefined' &&
    typeof window.matchMedia === 'function' &&
    window.matchMedia('(prefers-reduced-motion: reduce)').matches;

  let renderer: WebGLRenderer | null = null;
  let scene: Scene | null = null;
  let rafId = 0;
  let resizeObserver: ResizeObserver | null = null;
  let intersectionObserver: IntersectionObserver | null = null;
  let isVisible = true;
  let destroyed = false;
  const cleanups: Array<() => void> = [];

  let expandedTex: CanvasTexture | null = null;
  let collapsedTex: CanvasTexture | null = null;
  let expandedCanvas: HTMLCanvasElement | null = null;
  let collapsedCanvas: HTMLCanvasElement | null = null;
  let glassMat: MeshPhysicalMaterial | null = null;
  let rimMat: MeshStandardMaterial | null = null;
  let glassCoverMat: MeshPhysicalMaterial | null = null;
  let bezelMat: MeshStandardMaterial | null = null;

  const updateTexturesAndMaterials = (): void => {
    renderFallback();
    if (expandedCanvas && expandedTex) {
      drawExpandedCanvas(expandedCanvas, metricMode, themeMode);
      expandedTex.needsUpdate = true;
    }
    if (collapsedCanvas && collapsedTex) {
      drawCollapsedCanvas(collapsedCanvas, metricMode, themeMode);
      collapsedTex.needsUpdate = true;
    }
    if (glassMat && rimMat && glassCoverMat && bezelMat) {
      if (themeMode === 'light') {
        glassMat.color.setHex(0xe8eef8);
        glassMat.opacity = 0.92;
        rimMat.color.setHex(0xffffff);
        rimMat.opacity = 0.72;
        glassCoverMat.opacity = 0.14;
        bezelMat.color.setHex(0x2a303c);
      } else {
        glassMat.color.setHex(0x161b25);
        glassMat.opacity = 0.88;
        rimMat.color.setHex(0xdce8ff);
        rimMat.opacity = 0.28;
        glassCoverMat.opacity = 0.1;
        bezelMat.color.setHex(0x202531);
      }
    }
    hudRight.textContent = viewMode === 'collapsed' ? '290 × 30 px notch' : '392 × 256 @2x';
  };

  if (!prefersStatic) {
    try {
      renderer = new WebGLRenderer({
        canvas,
        antialias: true,
        alpha: true,
        powerPreference: 'high-performance',
      });
      renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
      renderer.outputColorSpace = SRGBColorSpace;
      renderer.toneMapping = ACESFilmicToneMapping;
      renderer.toneMappingExposure = 1.08;
      renderer.setClearColor(0x000000, 0);

      scene = new Scene();
      const camera = new PerspectiveCamera(35, 1.35, 0.1, 40);
      camera.position.set(0, -0.05, 5.4);

      const ambient = new AmbientLight(0xd9e6ff, 0.85);
      const keyLight = new DirectionalLight(0xffffff, 2.2);
      keyLight.position.set(2.4, 3.6, 4.2);

      const rimLight = new PointLight(0x2ac4d6, 3.2, 12);
      rimLight.position.set(-2.6, 1.6, 2.5);

      const fillLight = new PointLight(0x0a84ff, 2.0, 10);
      fillLight.position.set(2.8, -1.8, 2.2);

      scene.add(ambient, keyLight, rimLight, fillLight);

      const rig = new Group();
      scene.add(rig);

      // Tactile machined-aluminum monitor top bezel
      bezelMat = new MeshStandardMaterial({
        color: 0x202531,
        metalness: 0.78,
        roughness: 0.34,
      });
      const bezelGeo = new RoundedBoxGeometry(6.1, 0.36, 0.42, 4, 0.08);
      const bezelMesh = new Mesh(bezelGeo, bezelMat);
      bezelMesh.position.set(0, 1.48, -0.06);

      const bezelLipGeo = new BoxGeometry(5.96, 0.025, 0.43);
      const bezelLipMat = new MeshStandardMaterial({
        color: 0x8ea0ba,
        metalness: 0.85,
        roughness: 0.25,
      });
      const bezelLipMesh = new Mesh(bezelLipGeo, bezelLipMat);
      bezelLipMesh.position.set(0, 1.305, -0.055);

      const camDotGeo = new BoxGeometry(0.11, 0.06, 0.05);
      const camDotMat = new MeshStandardMaterial({
        color: 0x07090e,
        metalness: 0.3,
        roughness: 0.15,
      });
      const camDot = new Mesh(camDotGeo, camDotMat);
      camDot.position.set(0, 1.48, 0.145);

      rig.add(bezelMesh, bezelLipMesh, camDot);

      // Liquid Glass Notch / Deck Group anchored below top bezel
      const notchGroup = new Group();
      notchGroup.position.set(0, 0.02, 0.04);
      rig.add(notchGroup);

      glassMat = new MeshPhysicalMaterial({
        color: 0x161b25,
        roughness: 0.16,
        metalness: 0.08,
        clearcoat: 1,
        clearcoatRoughness: 0.08,
        reflectivity: 0.92,
        transparent: true,
        opacity: 0.88,
      });

      const glassGeo = new RoundedBoxGeometry(4.06, 2.68, 0.22, 5, 0.18);
      const glassMesh = new Mesh(glassGeo, glassMat);
      notchGroup.add(glassMesh);

      rimMat = new MeshStandardMaterial({
        color: 0xdce8ff,
        metalness: 0.65,
        roughness: 0.18,
        transparent: true,
        opacity: 0.28,
      });
      const rimGeo = new RoundedBoxGeometry(4.09, 2.71, 0.19, 4, 0.19);
      const rimMesh = new Mesh(rimGeo, rimMat);
      rimMesh.position.z = -0.01;
      notchGroup.add(rimMesh);

      // 2x DPI Expanded & Collapsed CanvasTextures
      expandedCanvas = document.createElement('canvas');
      expandedCanvas.width = 784;
      expandedCanvas.height = 512;
      drawExpandedCanvas(expandedCanvas, metricMode, themeMode);
      expandedTex = new CanvasTexture(expandedCanvas);
      expandedTex.colorSpace = SRGBColorSpace;
      expandedTex.anisotropy = Math.min(4, renderer.capabilities.getMaxAnisotropy());

      const expandedScreenMat = new MeshStandardMaterial({
        map: expandedTex,
        roughness: 0.24,
        metalness: 0.04,
        transparent: true,
        opacity: 1,
      });
      const expandedScreen = new Mesh(new PlaneGeometry(3.88, 2.53), expandedScreenMat);
      expandedScreen.position.z = 0.114;
      notchGroup.add(expandedScreen);

      collapsedCanvas = document.createElement('canvas');
      collapsedCanvas.width = 580;
      collapsedCanvas.height = 112;
      drawCollapsedCanvas(collapsedCanvas, metricMode, themeMode);
      collapsedTex = new CanvasTexture(collapsedCanvas);
      collapsedTex.colorSpace = SRGBColorSpace;
      collapsedTex.anisotropy = Math.min(4, renderer.capabilities.getMaxAnisotropy());

      const collapsedScreenMat = new MeshStandardMaterial({
        map: collapsedTex,
        roughness: 0.22,
        metalness: 0.04,
        transparent: true,
        opacity: 0,
      });
      const collapsedScreen = new Mesh(new PlaneGeometry(2.74, 0.52), collapsedScreenMat);
      collapsedScreen.position.z = 0.115;
      collapsedScreen.visible = false;
      notchGroup.add(collapsedScreen);

      glassCoverMat = new MeshPhysicalMaterial({
        color: 0xffffff,
        roughness: 0.06,
        metalness: 0,
        clearcoat: 1,
        clearcoatRoughness: 0.04,
        transparent: true,
        opacity: 0.1,
      });
      const coverMesh = new Mesh(new PlaneGeometry(3.92, 2.56), glassCoverMat);
      coverMesh.position.z = 0.119;
      notchGroup.add(coverMesh);

      let targetYaw = -0.05;
      let targetPitch = 0.04;
      let currentYaw = targetYaw;
      let currentPitch = targetPitch;
      let morphT = 0; // 0 = expanded, 1 = collapsed

      const maxRad = (7 * Math.PI) / 180;

      const onPointerMove = (ev: PointerEvent): void => {
        const rect = frame.getBoundingClientRect();
        if (rect.width <= 0 || rect.height <= 0) {
          return;
        }
        const nx = ((ev.clientX - rect.left) / rect.width) * 2 - 1;
        const ny = ((ev.clientY - rect.top) / rect.height) * 2 - 1;
        targetYaw = Math.max(-maxRad, Math.min(maxRad, nx * maxRad));
        targetPitch = Math.max(-maxRad, Math.min(maxRad, ny * maxRad));
      };

      const onPointerLeave = (): void => {
        targetYaw = -0.04;
        targetPitch = 0.03;
      };

      frame.addEventListener('pointermove', onPointerMove, { passive: true });
      frame.addEventListener('pointerleave', onPointerLeave, { passive: true });
      cleanups.push(() => {
        frame.removeEventListener('pointermove', onPointerMove);
        frame.removeEventListener('pointerleave', onPointerLeave);
      });

      const syncViewport = (): void => {
        if (!renderer) {
          return;
        }
        const width = Math.max(280, frame.clientWidth);
        const height = Math.max(280, frame.clientHeight);
        renderer.setSize(width, height, false);
        camera.aspect = width / height;
        camera.position.z = width < 440 ? 6.4 : 5.4;
        camera.updateProjectionMatrix();
      };

      syncViewport();
      resizeObserver = new ResizeObserver(syncViewport);
      resizeObserver.observe(frame);

      const renderFrame = (): void => {
        if (destroyed || !renderer || !scene) {
          return;
        }
        if (isVisible) {
          rafId = window.requestAnimationFrame(renderFrame);
        }

        const targetMorph = viewMode === 'collapsed' ? 1 : 0;
        morphT += (targetMorph - morphT) * 0.14;

        currentYaw += (targetYaw - currentYaw) * 0.1;
        currentPitch += (targetPitch - currentPitch) * 0.1;

        rig.rotation.y = currentYaw;
        rig.rotation.x = currentPitch - scrollProgress * 0.07;
        rig.position.y = scrollProgress * 0.22;

        // Morph Liquid Glass shell smoothly from 392x256 deck to 290x30 top-bar notch
        const shellScaleX = 1 - morphT * 0.31;
        const shellScaleY = 1 - morphT * 0.79;
        const shellScaleZ = 1 - morphT * 0.14;
        glassMesh.scale.set(shellScaleX, shellScaleY, shellScaleZ);
        rimMesh.scale.set(shellScaleX, shellScaleY, shellScaleZ);
        coverMesh.scale.set(shellScaleX, shellScaleY, 1);

        // Anchor upward to flush underside of aluminum bezel (y = 1.30)
        notchGroup.position.y = 0.02 + morphT * 1.0;

        const expOpacity = Math.max(0, 1 - morphT * 2.1);
        const colOpacity = Math.max(0, (morphT - 0.35) / 0.65);

        expandedScreenMat.opacity = expOpacity;
        expandedScreen.visible = expOpacity > 0.02;

        collapsedScreenMat.opacity = colOpacity;
        collapsedScreen.visible = colOpacity > 0.02;

        renderer.render(scene, camera);
      };

      intersectionObserver = new IntersectionObserver(
        (entries) => {
          const visible = entries.some((entry) => entry.isIntersecting);
          if (visible && !isVisible) {
            isVisible = true;
            rafId = window.requestAnimationFrame(renderFrame);
          } else if (!visible) {
            isVisible = false;
            window.cancelAnimationFrame(rafId);
          }
        },
        { threshold: 0.05 },
      );
      intersectionObserver.observe(frame);
      rafId = window.requestAnimationFrame(renderFrame);

      if (typeof document !== 'undefined' && 'fonts' in document) {
        void document.fonts.ready.then(() => {
          if (!destroyed) {
            updateTexturesAndMaterials();
          }
        });
      }
    } catch {
      canvas.hidden = true;
      fallback.hidden = false;
      hud.hidden = true;
    }
  } else {
    canvas.hidden = true;
    fallback.hidden = false;
    hud.hidden = true;
  }

  const viewControl = makeSegmented<StageViewMode>(
    'Notch presentation state',
    [
      { id: 'collapsed', text: 'Collapsed Notch' },
      { id: 'expanded', text: 'Expanded Deck' },
    ],
    viewMode,
    (next) => {
      if (viewMode === next) {
        return;
      }
      viewMode = next;
      updateTexturesAndMaterials();
      emitStateChange();
    },
  );

  const metricControl = makeSegmented<StageMetricMode>(
    'Quota readout mode',
    [
      { id: 'left', text: 'Left' },
      { id: 'used', text: 'Used' },
    ],
    metricMode,
    (next) => {
      if (metricMode === next) {
        return;
      }
      metricMode = next;
      updateTexturesAndMaterials();
      emitStateChange();
    },
  );

  const themeControl = makeSegmented<StageThemeMode>(
    'Liquid Glass appearance',
    [
      { id: 'dark', text: 'Dark' },
      { id: 'light', text: 'Light' },
    ],
    themeMode,
    (next) => {
      if (themeMode === next) {
        return;
      }
      themeMode = next;
      updateTexturesAndMaterials();
      emitStateChange();
    },
  );

  controls.append(viewControl.element, metricControl.element, themeControl.element);

  shell.append(frame, controls);
  container.replaceChildren(shell);

  return {
    setScrollProgress(progress: number): void {
      scrollProgress = Math.max(0, Math.min(1, progress));
    },
    setMetricMode(metric: StageMetricMode): void {
      if (metricMode === metric) {
        return;
      }
      metricMode = metric;
      metricControl.setValue(metric);
      updateTexturesAndMaterials();
    },
    setThemeMode(theme: StageThemeMode): void {
      if (themeMode === theme) {
        return;
      }
      themeMode = theme;
      themeControl.setValue(theme);
      updateTexturesAndMaterials();
    },
    onStateChange(listener: (state: StageSyncState) => void): () => void {
      stateListeners.add(listener);
      return () => {
        stateListeners.delete(listener);
      };
    },
    destroy(): void {
      destroyed = true;
      stateListeners.clear();
      for (const cleanup of cleanups) {
        cleanup();
      }
      cleanups.length = 0;
      window.cancelAnimationFrame(rafId);
      resizeObserver?.disconnect();
      intersectionObserver?.disconnect();
      expandedTex?.dispose();
      collapsedTex?.dispose();
      if (scene) {
        scene.traverse((obj) => {
          if (obj instanceof Mesh) {
            obj.geometry.dispose();
            if (Array.isArray(obj.material)) {
              for (const mat of obj.material) {
                mat.dispose();
              }
            } else {
              obj.material.dispose();
            }
          }
        });
      }
      renderer?.dispose();
      renderer = null;
      scene = null;
      container.replaceChildren();
    },
  };
}
