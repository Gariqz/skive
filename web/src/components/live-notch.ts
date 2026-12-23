import gsap from 'gsap';

import { RELEASE_INFO } from '../data/releases';
import type { SkiveStageController, StageMetricMode, StageThemeMode } from '../scene/skive-stage-3d';

export type NotchSectionId = 'hero' | 'showcase' | 'providers' | 'benchmarks' | 'download';

type NotchTabId = 'overview' | 'advisor' | 'providers';
type TaskWeight = 'light' | 'medium' | 'heavy';
type AlertThreshold = 15 | 20 | 30;
type QuotaTone = 'healthy' | 'caution' | 'critical';
type VerdictKind = 'allow' | 'soft_brake' | 'switch_recommended';

interface NotchProviderSeed {
  id: 'antigravity' | 'claude_code' | 'codex' | 'cursor' | 'github_copilot' | 'gemini_cli';
  shortName: string;
  name: string;
  tier: string;
  windowLabel: string;
  isSessionPool: boolean;
  stepMinutes: number;
  leftPct: number;
  elapsedRatio: number;
  resetText: string;
  authTier: string;
  sparkline: ReadonlyArray<number>;
  defaultEnabled: boolean;
}

interface NotchProviderState {
  id: NotchProviderSeed['id'];
  shortName: string;
  name: string;
  tier: string;
  windowLabel: string;
  isSessionPool: boolean;
  stepMinutes: number;
  leftPct: number;
  elapsedRatio: number;
  resetText: string;
  authTier: string;
  sparkline: number[];
  enabled: boolean;
}

const PROVIDER_SEEDS: ReadonlyArray<NotchProviderSeed> = [
  {
    id: 'antigravity',
    shortName: 'AG',
    name: 'Antigravity',
    tier: 'Google AI Pro',
    windowLabel: 'Session 5h',
    isSessionPool: true,
    stepMinutes: 25,
    leftPct: 80,
    elapsedRatio: 0.42,
    resetText: 'Reset 3h 40m',
    authTier: 'Tier 1 · agy CLI',
    sparkline: [96, 94, 91, 88, 85, 82, 80],
    defaultEnabled: true,
  },
  {
    id: 'claude_code',
    shortName: 'CC',
    name: 'Claude Code',
    tier: 'Max',
    windowLabel: 'Session 5h',
    isSessionPool: true,
    stepMinutes: 18,
    leftPct: 34,
    elapsedRatio: 0.56,
    resetText: 'Reset 2h 15m',
    authTier: 'OAuth · ~/.claude',
    sparkline: [78, 69, 60, 52, 46, 40, 34],
    defaultEnabled: true,
  },
  {
    id: 'codex',
    shortName: 'CX',
    name: 'Codex',
    tier: 'Pro',
    windowLabel: 'Session 5h',
    isSessionPool: true,
    stepMinutes: 12,
    leftPct: 14,
    elapsedRatio: 0.68,
    resetText: 'Reset 3h 05m',
    authTier: 'ChatGPT OAuth',
    sparkline: [64, 52, 41, 33, 25, 19, 14],
    defaultEnabled: true,
  },
  {
    id: 'cursor',
    shortName: 'CR',
    name: 'Cursor',
    tier: 'Pro',
    windowLabel: 'Weekly',
    isSessionPool: false,
    stepMinutes: 360,
    leftPct: 82,
    elapsedRatio: 0.32,
    resetText: 'Reset 4d 11h',
    authTier: 'SQLite · Read-only',
    sparkline: [98, 95, 93, 90, 87, 85, 82],
    defaultEnabled: true,
  },
  {
    id: 'github_copilot',
    shortName: 'GH',
    name: 'GitHub Copilot',
    tier: 'Individual',
    windowLabel: 'Monthly',
    isSessionPool: false,
    stepMinutes: 1440,
    leftPct: 68,
    elapsedRatio: 0.4,
    resetText: 'Reset 18d 6h',
    authTier: 'gh hosts.yml',
    sparkline: [91, 87, 83, 79, 75, 71, 68],
    defaultEnabled: false,
  },
  {
    id: 'gemini_cli',
    shortName: 'GM',
    name: 'Gemini CLI',
    tier: 'Free',
    windowLabel: 'Daily',
    isSessionPool: true,
    stepMinutes: 60,
    leftPct: 52,
    elapsedRatio: 0.55,
    resetText: 'Reset 9h 20m',
    authTier: 'CLI OAuth',
    sparkline: [88, 82, 74, 68, 62, 57, 52],
    defaultEnabled: false,
  },
];

const WEIGHT_COSTS: Record<TaskWeight, { label: string; cost: number; desc: string }> = {
  light: { label: 'Light', cost: 8, desc: 'Single-file patch or review (~8%)' },
  medium: { label: 'Medium', cost: 18, desc: 'Multi-file feature or debug (~18%)' },
  heavy: { label: 'Heavy', cost: 32, desc: 'Refactor, test loop, or migration (~32%)' },
};

const SVG_NS = 'http://www.w3.org/2000/svg';
const HOVER_ENTER_MS = 160;
const HOVER_LEAVE_MS = 260;

function prefersReducedMotion(): boolean {
  if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') {
    return false;
  }
  return window.matchMedia('(prefers-reduced-motion: reduce)').matches;
}

function getTone(usedPct: number): QuotaTone {
  if (usedPct >= 85) {
    return 'critical';
  }
  if (usedPct >= 60) {
    return 'caution';
  }
  return 'healthy';
}

function formatDuration(minutes: number): string {
  const rounded = Math.max(1, Math.round(minutes));
  if (rounded < 60) {
    return `${rounded}m`;
  }
  if (rounded < 1440) {
    const h = Math.floor(rounded / 60);
    const m = rounded % 60;
    return m > 0 ? `${h}h ${m}m` : `${h}h`;
  }
  const d = Math.floor(rounded / 1440);
  const h = Math.floor((rounded % 1440) / 60);
  return h > 0 ? `${d}d ${h}h` : `${d}d`;
}

function computeEtaText(provider: NotchProviderState): string {
  if (provider.leftPct <= 0) {
    return 'Depleted now';
  }
  const points = provider.sparkline;
  const totalDrop = Math.max(0, points[0] - points[points.length - 1]);
  const perStep = totalDrop / Math.max(1, points.length - 1);
  if (perStep < 0.35) {
    return 'Steady pace';
  }
  const stepsRemaining = provider.leftPct / perStep;
  return `Out ${formatDuration(stepsRemaining * provider.stepMinutes)}`;
}

function createMarkSvg(size: number): SVGSVGElement {
  const svg = document.createElementNS(SVG_NS, 'svg');
  svg.setAttribute('viewBox', '0 0 64 64');
  svg.setAttribute('width', String(size));
  svg.setAttribute('height', String(size));
  svg.setAttribute('fill', 'none');
  svg.setAttribute('aria-hidden', 'true');
  svg.classList.add('ln-mark');

  const bar = document.createElementNS(SVG_NS, 'path');
  bar.setAttribute('d', 'M13 10H57L51 22H13V10Z');
  bar.setAttribute('fill', 'var(--ln-ink)');

  const tick1 = document.createElementNS(SVG_NS, 'path');
  tick1.setAttribute('d', 'M13 27H48.5L45.5 33H13V27Z');
  tick1.setAttribute('fill', 'var(--ln-accent)');

  const tick2 = document.createElementNS(SVG_NS, 'path');
  tick2.setAttribute('d', 'M13 38H43L40 44H13V38Z');
  tick2.setAttribute('fill', 'var(--ln-ink)');
  tick2.setAttribute('fill-opacity', '0.72');

  const tick3 = document.createElementNS(SVG_NS, 'path');
  tick3.setAttribute('d', 'M13 49H37.5L34.5 55H13V49Z');
  tick3.setAttribute('fill', 'var(--ln-ink)');
  tick3.setAttribute('fill-opacity', '0.40');

  svg.append(bar, tick1, tick2, tick3);
  return svg;
}

function createEarSvg(side: 'left' | 'right', size: number): SVGSVGElement {
  const svg = document.createElementNS(SVG_NS, 'svg');
  svg.setAttribute('viewBox', '0 0 10 10');
  svg.setAttribute('width', String(size));
  svg.setAttribute('height', String(size));
  svg.setAttribute('aria-hidden', 'true');
  svg.classList.add('ln-ear', side === 'left' ? 'ln-ear-left' : 'ln-ear-right');

  const fill = document.createElementNS(SVG_NS, 'path');
  fill.setAttribute(
    'd',
    side === 'left' ? 'M0 0 H10 V10 A10 10 0 0 0 0 0 Z' : 'M0 0 H10 A10 10 0 0 0 0 10 Z',
  );
  fill.setAttribute('fill', 'var(--ln-shell-solid)');

  const stroke = document.createElementNS(SVG_NS, 'path');
  stroke.setAttribute(
    'd',
    side === 'left' ? 'M10 10 A10 10 0 0 0 0 0' : 'M10 0 A10 10 0 0 0 0 10',
  );
  stroke.setAttribute('fill', 'none');
  stroke.setAttribute('stroke', 'var(--ln-border)');
  stroke.setAttribute('stroke-width', '1');

  svg.append(fill, stroke);
  return svg;
}

function createUiIcon(kind: 'sun' | 'moon' | 'pin' | 'refresh' | 'close' | 'burn' | 'reset'): SVGSVGElement {
  const svg = document.createElementNS(SVG_NS, 'svg');
  svg.setAttribute('viewBox', '0 0 16 16');
  svg.setAttribute('width', '14');
  svg.setAttribute('height', '14');
  svg.setAttribute('fill', 'none');
  svg.setAttribute('stroke', 'currentColor');
  svg.setAttribute('stroke-width', '1.5');
  svg.setAttribute('stroke-linecap', 'round');
  svg.setAttribute('stroke-linejoin', 'round');
  svg.setAttribute('aria-hidden', 'true');

  if (kind === 'sun') {
    const circle = document.createElementNS(SVG_NS, 'circle');
    circle.setAttribute('cx', '8');
    circle.setAttribute('cy', '8');
    circle.setAttribute('r', '2.8');
    const rays = document.createElementNS(SVG_NS, 'path');
    rays.setAttribute(
      'd',
      'M8 1.6V3.1M8 12.9V14.4M1.6 8H3.1M12.9 8H14.4M3.5 3.5L4.55 4.55M11.45 11.45L12.5 12.5M12.5 3.5L11.45 4.55M4.55 11.45L3.5 12.5',
    );
    svg.append(circle, rays);
    return svg;
  }

  if (kind === 'moon') {
    const path = document.createElementNS(SVG_NS, 'path');
    path.setAttribute('d', 'M12.9 9.8A5.2 5.2 0 1 1 6.2 3.1A4.1 4.1 0 0 0 12.9 9.8Z');
    svg.append(path);
    return svg;
  }

  if (kind === 'pin') {
    const path = document.createElementNS(SVG_NS, 'path');
    path.setAttribute('d', 'M5.5 2.5H10.5L9.8 6.8L12 8.8V10H8.6V13.8L8 14.3L7.4 13.8V10H4V8.8L6.2 6.8L5.5 2.5Z');
    svg.append(path);
    return svg;
  }

  if (kind === 'refresh') {
    const arc = document.createElementNS(SVG_NS, 'path');
    arc.setAttribute('d', 'M13.2 8A5.2 5.2 0 1 1 11.7 4.3M13.2 2.6V5.1H10.7');
    svg.append(arc);
    return svg;
  }

  if (kind === 'close') {
    const path = document.createElementNS(SVG_NS, 'path');
    path.setAttribute('d', 'M4 4L12 12M12 4L4 12');
    svg.append(path);
    return svg;
  }

  if (kind === 'burn') {
    const path = document.createElementNS(SVG_NS, 'path');
    path.setAttribute('d', 'M8 2.4V13.6M4.2 9.4L8 13.6L11.8 9.4');
    svg.append(path);
    return svg;
  }

  const path = document.createElementNS(SVG_NS, 'path');
  path.setAttribute('d', 'M3.2 6.8A5 5 0 1 1 4.5 11.4M3.2 3.5V6.8H6.5');
  svg.append(path);
  return svg;
}

function createSparklineSvg(points: ReadonlyArray<number>, tone: QuotaTone): SVGSVGElement {
  const width = 220;
  const height = 44;
  const padX = 4;
  const padY = 5;
  const innerW = width - padX * 2;
  const innerH = height - padY * 2;

  const svg = document.createElementNS(SVG_NS, 'svg');
  svg.setAttribute('viewBox', `0 0 ${width} ${height}`);
  svg.setAttribute('class', 'ln-sparkline');
  svg.setAttribute('data-tone', tone);
  svg.setAttribute('aria-hidden', 'true');

  const gridLine = document.createElementNS(SVG_NS, 'line');
  gridLine.setAttribute('x1', String(padX));
  gridLine.setAttribute('x2', String(width - padX));
  gridLine.setAttribute('y1', String(height - padY));
  gridLine.setAttribute('y2', String(height - padY));
  gridLine.setAttribute('stroke', 'var(--ln-border)');
  gridLine.setAttribute('stroke-width', '1');

  const coords = points.map((val, idx) => {
    const ratioX = points.length > 1 ? idx / (points.length - 1) : 1;
    const clamped = Math.max(0, Math.min(100, val));
    const x = padX + ratioX * innerW;
    const y = padY + (1 - clamped / 100) * innerH;
    return { x, y };
  });

  const linePoints = coords.map((pt) => `${pt.x.toFixed(1)},${pt.y.toFixed(1)}`).join(' ');
  const lastPt = coords[coords.length - 1];
  const firstPt = coords[0];
  const areaPoints = `${firstPt.x.toFixed(1)},${(height - padY).toFixed(1)} ${linePoints} ${lastPt.x.toFixed(1)},${(height - padY).toFixed(1)}`;

  const area = document.createElementNS(SVG_NS, 'polygon');
  area.setAttribute('points', areaPoints);
  area.setAttribute('class', 'ln-sparkline-area');

  const polyline = document.createElementNS(SVG_NS, 'polyline');
  polyline.setAttribute('points', linePoints);
  polyline.setAttribute('fill', 'none');
  polyline.setAttribute('stroke-width', '1.8');
  polyline.setAttribute('stroke-linecap', 'round');
  polyline.setAttribute('stroke-linejoin', 'round');
  polyline.setAttribute('class', 'ln-sparkline-stroke');

  const dot = document.createElementNS(SVG_NS, 'circle');
  dot.setAttribute('cx', lastPt.x.toFixed(1));
  dot.setAttribute('cy', lastPt.y.toFixed(1));
  dot.setAttribute('r', '2.8');
  dot.setAttribute('class', 'ln-sparkline-dot');

  svg.append(gridLine, area, polyline, dot);
  return svg;
}

function isEditableTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) {
    return false;
  }
  const tag = target.tagName;
  return tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || target.isContentEditable;
}

function cloneSeeds(): NotchProviderState[] {
  return PROVIDER_SEEDS.map((seed) => ({
    id: seed.id,
    shortName: seed.shortName,
    name: seed.name,
    tier: seed.tier,
    windowLabel: seed.windowLabel,
    isSessionPool: seed.isSessionPool,
    stepMinutes: seed.stepMinutes,
    leftPct: seed.leftPct,
    elapsedRatio: seed.elapsedRatio,
    resetText: seed.resetText,
    authTier: seed.authTier,
    sparkline: [...seed.sparkline],
    enabled: seed.defaultEnabled,
  }));
}

export interface LiveNotchHandle {
  element: HTMLElement;
  setActiveSection: (section: NotchSectionId) => void;
  setShowcaseCaption: (caption: string) => void;
  setRouteContext: (view: 'landing' | 'docs', docsChapterTitle?: string) => void;
  bindStage: (stage: SkiveStageController | null) => void;
  setMetricMode: (metric: StageMetricMode) => void;
  setThemeMode: (theme: StageThemeMode) => void;
  destroy: () => void;
}

export function createLiveNotch(onNavigate: (target: string) => void): LiveNotchHandle {
  let providers: NotchProviderState[] = cloneSeeds();
  let metricMode: StageMetricMode = 'left';
  let themeMode: StageThemeMode = 'dark';
  let activeTab: NotchTabId = 'overview';
  let selectedProviderId: NotchProviderState['id'] | null = null;
  let taskWeight: TaskWeight = 'medium';
  let advisorTargetId: NotchProviderState['id'] = 'antigravity';
  let alertThreshold: AlertThreshold = 20;

  let isExpanded = false;
  let isPinned = false;
  let hasInteracted = false;
  let routeView: 'landing' | 'docs' = 'landing';
  let activeSection: NotchSectionId = 'hero';
  let showcaseCaption = 'Live notch · 4-bar mark';
  let docsChapterTitle = 'Quick start';
  let lastUpdatedText = 'Updated just now';
  let scrollYAtOpen = 0;

  let hoverEnterTimer: number | null = null;
  let hoverLeaveTimer: number | null = null;
  let unbindStageListener: (() => void) | null = null;
  let boundStage: SkiveStageController | null = null;
  const cleanups: Array<() => void> = [];

  const getEnabledProviders = (): NotchProviderState[] => providers.filter((p) => p.enabled);

  const getBestPool = (): NotchProviderState => {
    const enabled = getEnabledProviders();
    const pool = enabled.filter((p) => p.isSessionPool);
    const list = pool.length > 0 ? pool : enabled;
    if (list.length === 0) {
      return providers[0];
    }
    return list.reduce((best, item) => (item.leftPct > best.leftPct ? item : best), list[0]);
  };

  const getAlertProviders = (): NotchProviderState[] =>
    getEnabledProviders().filter((p) => p.leftPct < alertThreshold);

  const isDemoModified = (): boolean =>
    providers.some((p, i) => p.leftPct !== PROVIDER_SEEDS[i].leftPct);

  const getProviderById = (id: NotchProviderState['id']): NotchProviderState =>
    providers.find((p) => p.id === id) ?? providers[0];

  // Root fixed container
  const root = document.createElement('div');
  root.className = 'live-notch-root';
  root.dataset.theme = themeMode;
  root.dataset.expanded = 'false';
  root.dataset.pinned = 'false';

  // Collapsed pill assembly
  const collapsedWrap = document.createElement('div');
  collapsedWrap.className = 'ln-collapsed-wrap';

  const collapsedBtn = document.createElement('button');
  collapsedBtn.type = 'button';
  collapsedBtn.className = 'ln-collapsed-pill';
  collapsedBtn.setAttribute('aria-expanded', 'false');
  collapsedBtn.setAttribute('aria-controls', 'live-notch-deck');

  const collapsedAlertDot = document.createElement('span');
  collapsedAlertDot.className = 'ln-alert-dot';
  collapsedAlertDot.setAttribute('aria-hidden', 'true');

  const collapsedLabelDesktop = document.createElement('span');
  collapsedLabelDesktop.className = 'ln-collapsed-label ln-collapsed-label-desktop tnum';

  const collapsedLabelMobile = document.createElement('span');
  collapsedLabelMobile.className = 'ln-collapsed-label ln-collapsed-label-mobile tnum';

  collapsedBtn.append(
    createMarkSvg(12),
    collapsedAlertDot,
    collapsedLabelDesktop,
    collapsedLabelMobile,
  );

  const cueChip = document.createElement('span');
  cueChip.className = 'ln-cue-chip';
  cueChip.textContent = 'Try notch · Alt+S';
  cueChip.setAttribute('aria-hidden', 'true');

  collapsedWrap.append(
    createEarSvg('left', 10),
    collapsedBtn,
    createEarSvg('right', 10),
    cueChip,
  );

  // Expanded deck assembly
  const expandedWrap = document.createElement('div');
  expandedWrap.className = 'ln-expanded-wrap';
  expandedWrap.id = 'live-notch-deck';
  expandedWrap.setAttribute('role', 'region');
  expandedWrap.setAttribute('aria-label', 'Skive interactive live notch');

  const expandedShell = document.createElement('div');
  expandedShell.className = 'ln-expanded-shell';

  // Header row inside deck
  const deckHeader = document.createElement('div');
  deckHeader.className = 'ln-header';

  const brandGroup = document.createElement('div');
  brandGroup.className = 'ln-brand';
  const brandTitle = document.createElement('span');
  brandTitle.className = 'ln-brand-name';
  brandTitle.textContent = 'Skive';
  brandGroup.append(createMarkSvg(14), brandTitle);

  const headerControls = document.createElement('div');
  headerControls.className = 'ln-header-controls';

  const metricToggle = document.createElement('div');
  metricToggle.className = 'ln-seg-mini';
  metricToggle.setAttribute('role', 'group');
  metricToggle.setAttribute('aria-label', 'Quota readout mode');

  const leftBtn = document.createElement('button');
  leftBtn.type = 'button';
  leftBtn.className = 'ln-seg-mini-btn is-active';
  leftBtn.textContent = 'Left';
  leftBtn.setAttribute('aria-pressed', 'true');

  const usedBtn = document.createElement('button');
  usedBtn.type = 'button';
  usedBtn.className = 'ln-seg-mini-btn';
  usedBtn.textContent = 'Used';
  usedBtn.setAttribute('aria-pressed', 'false');

  metricToggle.append(leftBtn, usedBtn);

  const themeBtn = document.createElement('button');
  themeBtn.type = 'button';
  themeBtn.className = 'ln-icon-btn';
  themeBtn.setAttribute('aria-label', 'Switch notch to Light mode');
  themeBtn.setAttribute('aria-pressed', 'false');
  themeBtn.title = 'Toggle Dark / Light preview';
  themeBtn.append(createUiIcon('sun'));

  const pinBtn = document.createElement('button');
  pinBtn.type = 'button';
  pinBtn.className = 'ln-icon-btn';
  pinBtn.setAttribute('aria-label', 'Pin notch open while scrolling');
  pinBtn.setAttribute('aria-pressed', 'false');
  pinBtn.title = 'Pin open while scrolling';
  pinBtn.append(createUiIcon('pin'));

  const refreshBtn = document.createElement('button');
  refreshBtn.type = 'button';
  refreshBtn.className = 'ln-icon-btn';
  refreshBtn.setAttribute('aria-label', 'Refresh telemetry (R)');
  refreshBtn.title = 'Refresh (R)';
  const refreshIcon = createUiIcon('refresh');
  refreshBtn.append(refreshIcon);

  const closeBtn = document.createElement('button');
  closeBtn.type = 'button';
  closeBtn.className = 'ln-icon-btn ln-close-btn';
  closeBtn.setAttribute('aria-label', 'Collapse notch (Esc)');
  closeBtn.title = 'Collapse (Esc)';
  closeBtn.append(createUiIcon('close'));

  headerControls.append(metricToggle, themeBtn, pinBtn, refreshBtn, closeBtn);
  deckHeader.append(brandGroup, headerControls);

  // Horizontal refresh sweep progress bar
  const sweepTrack = document.createElement('div');
  sweepTrack.className = 'ln-sweep-track';
  sweepTrack.setAttribute('aria-hidden', 'true');
  const sweepFill = document.createElement('div');
  sweepFill.className = 'ln-sweep-fill';
  sweepTrack.append(sweepFill);

  // Tab bar (Overview | Advisor | Providers)
  const tabList = document.createElement('div');
  tabList.className = 'ln-tabs';
  tabList.setAttribute('role', 'tablist');
  tabList.setAttribute('aria-label', 'Notch views');

  const tabEntries: ReadonlyArray<{ id: NotchTabId; label: string }> = [
    { id: 'overview', label: 'Overview' },
    { id: 'advisor', label: 'Advisor' },
    { id: 'providers', label: 'Providers' },
  ];
  const tabButtons = new Map<NotchTabId, HTMLButtonElement>();
  const panels = new Map<NotchTabId, HTMLElement>();

  for (const entry of tabEntries) {
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.id = `ln-tab-${entry.id}`;
    btn.className = entry.id === activeTab ? 'ln-tab is-active' : 'ln-tab';
    btn.setAttribute('role', 'tab');
    btn.setAttribute('aria-selected', entry.id === activeTab ? 'true' : 'false');
    btn.setAttribute('aria-controls', `ln-panel-${entry.id}`);
    btn.textContent = entry.label;
    btn.addEventListener('click', () => {
      activeTab = entry.id;
      syncTabs();
    });
    tabButtons.set(entry.id, btn);
    tabList.append(btn);
  }

  // Scrollable body containing the 3 tab panels
  const deckBody = document.createElement('div');
  deckBody.className = 'ln-body';

  // Panel 1: Overview
  const overviewPanel = document.createElement('div');
  overviewPanel.id = 'ln-panel-overview';
  overviewPanel.className = 'ln-panel';
  overviewPanel.setAttribute('role', 'tabpanel');
  overviewPanel.setAttribute('aria-labelledby', 'ln-tab-overview');

  const cardsGrid = document.createElement('div');
  cardsGrid.className = 'ln-cards-grid';

  interface CardRefs {
    btn: HTMLButtonElement;
    badge: HTMLSpanElement;
    value: HTMLSpanElement;
    suffix: HTMLSpanElement;
    fill: HTMLDivElement;
    pace: HTMLSpanElement;
    meta: HTMLSpanElement;
  }
  const cardRefsMap = new Map<NotchProviderState['id'], CardRefs>();

  const buildProviderCard = (p: NotchProviderState): CardRefs => {
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'ln-card';
    btn.setAttribute('aria-expanded', 'false');
    btn.setAttribute('aria-controls', 'ln-detail-drawer');

    const top = document.createElement('div');
    top.className = 'ln-card-top';

    const titleWrap = document.createElement('div');
    titleWrap.className = 'ln-card-title-wrap';
    const img = document.createElement('img');
    img.className = 'ln-provider-logo';
    img.src = `/assets/logos/${p.id}.png`;
    img.alt = '';
    img.width = 16;
    img.height = 16;
    img.loading = 'eager';
    const nameEl = document.createElement('span');
    nameEl.className = 'ln-card-name';
    nameEl.textContent = p.name;
    titleWrap.append(img, nameEl);

    const badge = document.createElement('span');
    badge.className = 'ln-best-badge';
    badge.textContent = 'Best Pool';
    badge.hidden = true;
    top.append(titleWrap, badge);

    const readoutRow = document.createElement('div');
    readoutRow.className = 'ln-card-readout';
    const windowEl = document.createElement('span');
    windowEl.className = 'ln-card-window';
    windowEl.textContent = p.windowLabel;
    const figureWrap = document.createElement('span');
    figureWrap.className = 'ln-card-figure tnum';
    const value = document.createElement('span');
    value.className = 'ln-card-val';
    const suffix = document.createElement('span');
    suffix.className = 'ln-card-suffix';
    figureWrap.append(value, document.createTextNode(' '), suffix);
    readoutRow.append(windowEl, figureWrap);

    const track = document.createElement('div');
    track.className = 'ln-meter-track';
    const fill = document.createElement('div');
    fill.className = 'ln-meter-fill';
    const pace = document.createElement('span');
    pace.className = 'ln-meter-pace';
    track.append(fill, pace);

    const meta = document.createElement('span');
    meta.className = 'ln-card-meta tnum';

    btn.append(top, readoutRow, track, meta);
    btn.addEventListener('click', () => {
      selectedProviderId = selectedProviderId === p.id ? null : p.id;
      renderOverview();
      renderDrawer();
    });

    return { btn, badge, value, suffix, fill, pace, meta };
  };

  for (const p of providers) {
    cardRefsMap.set(p.id, buildProviderCard(p));
  }

  // Inline Provider Detail Drawer
  const drawerEl = document.createElement('div');
  drawerEl.id = 'ln-detail-drawer';
  drawerEl.className = 'ln-drawer';
  drawerEl.hidden = true;

  // Footer strip inside Overview
  const deckFooter = document.createElement('div');
  deckFooter.className = 'ln-footer';
  const footerLeft = document.createElement('div');
  footerLeft.className = 'ln-footer-status';
  const footerDot = document.createElement('span');
  footerDot.className = 'ln-live-dot';
  const footerUpdated = document.createElement('span');
  footerUpdated.className = 'tnum';
  footerLeft.append(footerDot, footerUpdated);

  const footerResetBtn = document.createElement('button');
  footerResetBtn.type = 'button';
  footerResetBtn.className = 'ln-link-btn';
  footerResetBtn.textContent = 'Reset demo';
  footerResetBtn.hidden = true;
  footerResetBtn.addEventListener('click', () => {
    resetDemoQuotas();
  });

  const footerHint = document.createElement('span');
  footerHint.className = 'ln-footer-hint';
  footerHint.textContent = 'Alt+S · R';

  const footerRight = document.createElement('div');
  footerRight.className = 'ln-footer-right';
  footerRight.append(footerResetBtn, footerHint);
  deckFooter.append(footerLeft, footerRight);

  overviewPanel.append(cardsGrid, drawerEl, deckFooter);
  panels.set('overview', overviewPanel);

  // Panel 2: Advisor (Preflight)
  const advisorPanel = document.createElement('div');
  advisorPanel.id = 'ln-panel-advisor';
  advisorPanel.className = 'ln-panel';
  advisorPanel.setAttribute('role', 'tabpanel');
  advisorPanel.setAttribute('aria-labelledby', 'ln-tab-advisor');
  advisorPanel.hidden = true;
  panels.set('advisor', advisorPanel);

  // Panel 3: Providers (Settings)
  const providersPanel = document.createElement('div');
  providersPanel.id = 'ln-panel-providers';
  providersPanel.className = 'ln-panel';
  providersPanel.setAttribute('role', 'tabpanel');
  providersPanel.setAttribute('aria-labelledby', 'ln-tab-providers');
  providersPanel.hidden = true;
  panels.set('providers', providersPanel);

  deckBody.append(overviewPanel, advisorPanel, providersPanel);
  expandedShell.append(deckHeader, sweepTrack, tabList, deckBody);

  expandedWrap.append(
    createEarSvg('left', 12),
    expandedShell,
    createEarSvg('right', 12),
  );

  root.append(collapsedWrap, expandedWrap);

  // Initialize hidden state for expanded deck without flash
  gsap.set(expandedWrap, {
    opacity: 0,
    y: -6,
    scale: 0.97,
    visibility: 'hidden',
    pointerEvents: 'none',
  });
  gsap.set(expandedShell, {
    clipPath: 'inset(0 20% 88% 20% round 0 0 14px 14px)',
  });
  expandedWrap.inert = true;

  const getCollapsedText = (): { desktop: string; mobile: string } => {
    if (routeView === 'docs') {
      const shortDoc = docsChapterTitle.length > 18 ? `${docsChapterTitle.slice(0, 17)}…` : docsChapterTitle;
      return {
        desktop: `Docs · ${shortDoc}`,
        mobile: shortDoc,
      };
    }

    if (activeSection === 'showcase') {
      return {
        desktop: showcaseCaption,
        mobile: 'Showcase',
      };
    }
    if (activeSection === 'providers') {
      return {
        desktop: '15 providers · 4-tier auth',
        mobile: '15 providers',
      };
    }
    if (activeSection === 'benchmarks') {
      return {
        desktop: '0.79 MB · 0.00% CPU',
        mobile: '0.79 MB · 0%',
      };
    }
    if (activeSection === 'download') {
      return {
        desktop: `${RELEASE_INFO.version} · Ready`,
        mobile: `${RELEASE_INFO.version} · Get`,
      };
    }

    const best = getBestPool();
    const used = 100 - best.leftPct;
    const shown = metricMode === 'left' ? best.leftPct : used;
    return {
      desktop: `${best.name} · ${shown}% ${metricMode}`,
      mobile: `${best.shortName} ${shown}%`,
    };
  };

  const renderCollapsedPill = (): void => {
    const text = getCollapsedText();
    collapsedLabelDesktop.textContent = text.desktop;
    collapsedLabelMobile.textContent = text.mobile;

    const alerts = getAlertProviders();
    const hasAlert = alerts.length > 0;
    const criticalAlert = alerts.some((p) => p.leftPct <= 15);
    collapsedAlertDot.hidden = !hasAlert;
    collapsedAlertDot.dataset.severity = criticalAlert ? 'critical' : 'caution';

    cueChip.hidden = hasInteracted || isExpanded;

    const alertSummary = hasAlert ? `, ${alerts.length} quota alert active` : '';
    collapsedBtn.setAttribute(
      'aria-label',
      `Open Skive live notch: ${text.desktop}${alertSummary}. Shortcut Alt+S`,
    );
  };

  const renderOverview = (): void => {
    const best = getBestPool();
    const enabled = getEnabledProviders();

    // Ensure selected provider is still enabled
    if (selectedProviderId && !enabled.some((p) => p.id === selectedProviderId)) {
      selectedProviderId = null;
    }

    // Reconcile grid children in order while keeping node instances alive for smooth scaleX bar fills
    const desiredNodes: HTMLElement[] = [];
    for (const p of enabled) {
      const refs = cardRefsMap.get(p.id);
      if (!refs) {
        continue;
      }
      const usedPct = 100 - p.leftPct;
      const shownPct = metricMode === 'left' ? p.leftPct : usedPct;
      const tone = getTone(usedPct);
      const isSelected = selectedProviderId === p.id;
      const isBest = p.id === best.id && enabled.length > 1;

      refs.btn.classList.toggle('is-selected', isSelected);
      refs.btn.dataset.tone = tone;
      refs.btn.setAttribute('aria-expanded', isSelected ? 'true' : 'false');

      refs.badge.hidden = !isBest;
      refs.value.textContent = `${shownPct}%`;
      refs.value.dataset.tone = usedPct >= 60 ? tone : 'default';
      refs.suffix.textContent = metricMode;

      const scaleX = Math.max(0.02, Math.min(1, shownPct / 100));
      refs.fill.style.transform = `scaleX(${scaleX.toFixed(3)})`;
      refs.fill.dataset.tone = tone;

      const paceRatio = metricMode === 'left' ? 1 - p.elapsedRatio : p.elapsedRatio;
      refs.pace.style.left = `${(Math.max(0.04, Math.min(0.96, paceRatio)) * 100).toFixed(1)}%`;

      const eta = computeEtaText(p);
      refs.meta.textContent = p.isSessionPool ? `${eta} · ${p.resetText}` : p.resetText;

      desiredNodes.push(refs.btn);
    }

    const needsReorder =
      cardsGrid.children.length !== desiredNodes.length ||
      desiredNodes.some((node, idx) => cardsGrid.children.item(idx) !== node);
    if (needsReorder) {
      cardsGrid.replaceChildren(...desiredNodes);
    }

    const dirty = isDemoModified();
    footerResetBtn.hidden = !dirty;
    footerUpdated.textContent = dirty
      ? `Demo adjusted · ${lastUpdatedText}`
      : `Demo telemetry · ${lastUpdatedText}`;
  };

  const renderDrawer = (): void => {
    if (!selectedProviderId) {
      drawerEl.hidden = true;
      drawerEl.replaceChildren();
      return;
    }

    const p = getProviderById(selectedProviderId);
    const usedPct = 100 - p.leftPct;
    const shownPct = metricMode === 'left' ? p.leftPct : usedPct;
    const tone = getTone(usedPct);

    drawerEl.hidden = false;
    drawerEl.dataset.tone = tone;

    const head = document.createElement('div');
    head.className = 'ln-drawer-head';
    const titleGroup = document.createElement('div');
    titleGroup.className = 'ln-drawer-title';
    const nameEl = document.createElement('strong');
    nameEl.textContent = p.name;
    const authBadge = document.createElement('span');
    authBadge.className = 'ln-auth-badge';
    authBadge.textContent = p.authTier;
    titleGroup.append(nameEl, authBadge);

    const closeDrawerBtn = document.createElement('button');
    closeDrawerBtn.type = 'button';
    closeDrawerBtn.className = 'ln-drawer-close';
    closeDrawerBtn.setAttribute('aria-label', `Close ${p.name} details`);
    closeDrawerBtn.append(createUiIcon('close'));
    closeDrawerBtn.addEventListener('click', () => {
      selectedProviderId = null;
      renderOverview();
      renderDrawer();
    });
    head.append(titleGroup, closeDrawerBtn);

    const sparkWrap = document.createElement('div');
    sparkWrap.className = 'ln-sparkline-wrap';
    sparkWrap.append(createSparklineSvg(p.sparkline, tone));

    const statsRow = document.createElement('div');
    statsRow.className = 'ln-drawer-stats tnum';

    const makeStat = (label: string, val: string): HTMLElement => {
      const box = document.createElement('div');
      box.className = 'ln-drawer-stat';
      const l = document.createElement('span');
      l.className = 'ln-drawer-stat-label';
      l.textContent = label;
      const v = document.createElement('span');
      v.className = 'ln-drawer-stat-val';
      v.textContent = val;
      box.append(l, v);
      return box;
    };

    statsRow.append(
      makeStat(metricMode === 'left' ? 'Remaining' : 'Used', `${shownPct}%`),
      makeStat('Depletion', computeEtaText(p)),
      makeStat('Window', p.resetText.replace(/^Reset\s+/i, '')),
    );

    const actionRow = document.createElement('div');
    actionRow.className = 'ln-drawer-actions';

    const burnBtn = document.createElement('button');
    burnBtn.type = 'button';
    burnBtn.className = 'ln-burn-btn';
    burnBtn.disabled = p.leftPct <= 0;
    burnBtn.append(createUiIcon('burn'), document.createTextNode('Simulate +10% burn'));
    burnBtn.addEventListener('click', () => {
      if (p.leftPct <= 0) {
        return;
      }
      p.leftPct = Math.max(0, p.leftPct - 10);
      p.sparkline = [...p.sparkline.slice(1), p.leftPct];
      renderAll();
      // Keep focus on burn button if still enabled
      const updatedBtn = drawerEl.querySelector<HTMLButtonElement>('.ln-burn-btn');
      if (updatedBtn && !updatedBtn.disabled) {
        updatedBtn.focus();
      }
    });

    actionRow.append(burnBtn);

    if (isDemoModified()) {
      const resetLink = document.createElement('button');
      resetLink.type = 'button';
      resetLink.className = 'ln-link-btn';
      resetLink.textContent = 'Reset demo';
      resetLink.addEventListener('click', () => {
        resetDemoQuotas();
      });
      actionRow.append(resetLink);
    }

    drawerEl.replaceChildren(head, sparkWrap, statsRow, actionRow);
  };

  const renderAdvisor = (): void => {
    const target = getProviderById(advisorTargetId);
    const weightInfo = WEIGHT_COSTS[taskWeight];
    const afterPct = Math.max(0, target.leftPct - weightInfo.cost);
    const usedBefore = 100 - target.leftPct;
    const usedAfter = 100 - afterPct;

    let verdict: VerdictKind;
    let score: number;
    let rationale: string;

    if (afterPct >= 25 && target.leftPct >= alertThreshold + 10) {
      verdict = 'allow';
      score = Math.min(99, Math.round(58 + afterPct * 0.45));
      rationale = `Headroom stays healthy after this ${weightInfo.label.toLowerCase()} task (${afterPct}% left).`;
    } else if (afterPct >= 8 && target.leftPct >= alertThreshold) {
      verdict = 'soft_brake';
      score = Math.max(35, Math.min(72, Math.round(28 + afterPct * 0.9)));
      rationale = `Approaching caution margin. Split large loops or verify reset timing first.`;
    } else {
      verdict = 'switch_recommended';
      score = Math.max(5, Math.min(39, Math.round(afterPct * 1.4)));
      rationale = `${target.name} drops below safe headroom for a ${weightInfo.label.toLowerCase()} task.`;
    }

    const enabledOthers = getEnabledProviders().filter((p) => p.id !== target.id);
    const otherCandidates = enabledOthers.length > 0 ? enabledOthers : providers.filter((p) => p.id !== target.id);
    const bestAlt = otherCandidates.reduce((best, item) => {
      if (item.isSessionPool && !best.isSessionPool && item.leftPct >= best.leftPct - 10) {
        return item;
      }
      if (best.isSessionPool && !item.isSessionPool && best.leftPct >= item.leftPct - 10) {
        return best;
      }
      return item.leftPct > best.leftPct ? item : best;
    }, otherCandidates[0]);

    const intro = document.createElement('p');
    intro.className = 'ln-section-note';
    intro.textContent = 'Preflight check computed live from current notch quotas.';

    const controls = document.createElement('div');
    controls.className = 'ln-advisor-controls';

    const weightField = document.createElement('div');
    weightField.className = 'ln-field';
    const weightLabel = document.createElement('span');
    weightLabel.className = 'ln-field-label';
    weightLabel.textContent = 'Task weight';
    const weightGroup = document.createElement('div');
    weightGroup.className = 'ln-seg-wide';
    weightGroup.setAttribute('role', 'group');
    weightGroup.setAttribute('aria-label', 'Task weight');

    (['light', 'medium', 'heavy'] as const).forEach((w) => {
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = w === taskWeight ? 'ln-seg-wide-btn is-active' : 'ln-seg-wide-btn';
      btn.textContent = WEIGHT_COSTS[w].label;
      btn.setAttribute('aria-pressed', w === taskWeight ? 'true' : 'false');
      btn.addEventListener('click', () => {
        taskWeight = w;
        renderAdvisor();
      });
      weightGroup.append(btn);
    });
    weightField.append(weightLabel, weightGroup);

    const targetField = document.createElement('label');
    targetField.className = 'ln-field';
    const targetLabel = document.createElement('span');
    targetLabel.className = 'ln-field-label';
    targetLabel.textContent = 'Target provider';
    const select = document.createElement('select');
    select.className = 'ln-select';
    select.setAttribute('aria-label', 'Target provider for preflight check');
    for (const p of providers) {
      const opt = document.createElement('option');
      opt.value = p.id;
      const shown = metricMode === 'left' ? `${p.leftPct}% left` : `${100 - p.leftPct}% used`;
      opt.textContent = `${p.name} (${shown})${p.enabled ? '' : ' · hidden'}`;
      opt.selected = p.id === advisorTargetId;
      select.append(opt);
    }
    select.addEventListener('change', () => {
      advisorTargetId = select.value as NotchProviderState['id'];
      renderAdvisor();
    });
    targetField.append(targetLabel, select);
    controls.append(weightField, targetField);

    const verdictCard = document.createElement('div');
    verdictCard.className = 'ln-verdict-card';
    verdictCard.dataset.verdict = verdict;

    const verdictTop = document.createElement('div');
    verdictTop.className = 'ln-verdict-top';
    const badge = document.createElement('span');
    badge.className = 'ln-verdict-badge';
    badge.textContent = verdict;
    const scoreEl = document.createElement('span');
    scoreEl.className = 'ln-verdict-score tnum';
    scoreEl.textContent = `Score ${score} / 100`;
    verdictTop.append(badge, scoreEl);

    const projEl = document.createElement('div');
    projEl.className = 'ln-verdict-proj tnum';
    projEl.textContent =
      metricMode === 'left'
        ? `${target.name}: ${target.leftPct}% → ${afterPct}% left`
        : `${target.name}: ${usedBefore}% → ${usedAfter}% used`;

    const rationaleEl = document.createElement('p');
    rationaleEl.className = 'ln-verdict-desc';
    rationaleEl.textContent = `${weightInfo.desc}. ${rationale}`;

    verdictCard.append(verdictTop, projEl, rationaleEl);

    const altCard = document.createElement('div');
    altCard.className = 'ln-alt-card';
    const altMeta = document.createElement('div');
    altMeta.className = 'ln-alt-meta';
    const altLabel = document.createElement('span');
    altLabel.className = 'ln-field-label';
    altLabel.textContent = 'Best alternative pool';
    const altName = document.createElement('div');
    altName.className = 'ln-alt-name tnum';
    const altImg = document.createElement('img');
    altImg.className = 'ln-provider-logo';
    altImg.src = `/assets/logos/${bestAlt.id}.png`;
    altImg.alt = '';
    altImg.width = 16;
    altImg.height = 16;
    const altAfter = Math.max(0, bestAlt.leftPct - weightInfo.cost);
    const altScore = Math.min(99, Math.round(58 + altAfter * 0.45));
    const altText = document.createElement('span');
    altText.textContent =
      metricMode === 'left'
        ? `${bestAlt.name} · ${bestAlt.leftPct}% left (score ${altScore})`
        : `${bestAlt.name} · ${100 - bestAlt.leftPct}% used (score ${altScore})`;
    altName.append(altImg, altText);
    altMeta.append(altLabel, altName);

    const switchBtn = document.createElement('button');
    switchBtn.type = 'button';
    switchBtn.className = 'ln-switch-target-btn';
    switchBtn.textContent = 'Inspect';
    switchBtn.addEventListener('click', () => {
      advisorTargetId = bestAlt.id;
      renderAdvisor();
    });
    altCard.append(altMeta, switchBtn);

    advisorPanel.replaceChildren(intro, controls, verdictCard, altCard);
  };

  const renderProvidersSettings = (): void => {
    const enabledCount = getEnabledProviders().length;
    const alerts = getAlertProviders();

    const list = document.createElement('div');
    list.className = 'ln-settings-list';

    const noteEl = document.createElement('p');
    noteEl.className = 'ln-settings-note';
    noteEl.hidden = true;

    for (const p of providers) {
      const row = document.createElement('div');
      row.className = 'ln-setting-row';

      const info = document.createElement('div');
      info.className = 'ln-setting-info';
      const img = document.createElement('img');
      img.className = 'ln-provider-logo';
      img.src = `/assets/logos/${p.id}.png`;
      img.alt = '';
      img.width = 16;
      img.height = 16;
      const textWrap = document.createElement('div');
      textWrap.className = 'ln-setting-text';
      const nameEl = document.createElement('span');
      nameEl.className = 'ln-setting-name';
      nameEl.textContent = p.name;
      const subEl = document.createElement('span');
      subEl.className = 'ln-setting-sub tnum';
      const shown = metricMode === 'left' ? `${p.leftPct}% left` : `${100 - p.leftPct}% used`;
      subEl.textContent = `${p.windowLabel} · ${shown}`;
      textWrap.append(nameEl, subEl);
      info.append(img, textWrap);

      const toggle = document.createElement('button');
      toggle.type = 'button';
      toggle.className = p.enabled ? 'ln-switch is-on' : 'ln-switch';
      toggle.setAttribute('role', 'switch');
      toggle.setAttribute('aria-checked', p.enabled ? 'true' : 'false');
      toggle.setAttribute('aria-label', `Show ${p.name} in notch`);
      const knob = document.createElement('span');
      knob.className = 'ln-switch-knob';
      toggle.append(knob);
      toggle.addEventListener('click', () => {
        if (p.enabled && enabledCount <= 1) {
          noteEl.textContent = 'Keep at least one provider enabled in the notch.';
          noteEl.hidden = false;
          return;
        }
        p.enabled = !p.enabled;
        renderAll();
      });

      row.append(info, toggle);
      list.append(row);
    }

    const thresholdBlock = document.createElement('div');
    thresholdBlock.className = 'ln-threshold-block';
    const thHead = document.createElement('div');
    thHead.className = 'ln-threshold-head';
    const thLabel = document.createElement('span');
    thLabel.className = 'ln-field-label';
    thLabel.textContent = 'Alert threshold (remaining)';
    const thValue = document.createElement('span');
    thValue.className = 'ln-threshold-status tnum';
    thValue.dataset.severity = alerts.length > 0 ? 'caution' : 'healthy';
    thValue.textContent =
      alerts.length > 0
        ? `${alerts.length} alert${alerts.length === 1 ? '' : 's'} · ${alerts.map((a) => a.shortName).join(', ')}`
        : 'No alerts active';
    thHead.append(thLabel, thValue);

    const thGroup = document.createElement('div');
    thGroup.className = 'ln-seg-wide';
    thGroup.setAttribute('role', 'group');
    thGroup.setAttribute('aria-label', 'Low quota alert threshold');
    ([15, 20, 30] as const).forEach((val) => {
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = val === alertThreshold ? 'ln-seg-wide-btn is-active' : 'ln-seg-wide-btn';
      btn.textContent = `${val}%`;
      btn.setAttribute('aria-pressed', val === alertThreshold ? 'true' : 'false');
      btn.addEventListener('click', () => {
        alertThreshold = val;
        renderAll();
      });
      thGroup.append(btn);
    });
    thresholdBlock.append(thHead, thGroup);

    const foot = document.createElement('div');
    foot.className = 'ln-settings-foot';
    const copy = document.createElement('span');
    copy.className = 'ln-section-note';
    copy.textContent = 'Web preview uses sample data.';
    const dlLink = document.createElement('a');
    dlLink.className = 'ln-link-btn';
    dlLink.href = '/#download';
    dlLink.textContent = 'Install native app →';
    dlLink.addEventListener('click', (ev) => {
      ev.preventDefault();
      setExpanded(false);
      onNavigate('/#download');
    });
    foot.append(copy, dlLink);

    providersPanel.replaceChildren(list, noteEl, thresholdBlock, foot);
  };

  const syncTabs = (): void => {
    for (const [id, btn] of tabButtons.entries()) {
      const active = id === activeTab;
      btn.classList.toggle('is-active', active);
      btn.setAttribute('aria-selected', active ? 'true' : 'false');
    }
    for (const [id, panel] of panels.entries()) {
      panel.hidden = id !== activeTab;
    }
  };

  const syncHeaderControls = (): void => {
    leftBtn.classList.toggle('is-active', metricMode === 'left');
    leftBtn.setAttribute('aria-pressed', metricMode === 'left' ? 'true' : 'false');
    usedBtn.classList.toggle('is-active', metricMode === 'used');
    usedBtn.setAttribute('aria-pressed', metricMode === 'used' ? 'true' : 'false');

    const isLight = themeMode === 'light';
    root.dataset.theme = themeMode;
    themeBtn.setAttribute(
      'aria-label',
      isLight ? 'Switch notch to Dark mode' : 'Switch notch to Light mode',
    );
    themeBtn.setAttribute('aria-pressed', isLight ? 'true' : 'false');
    themeBtn.replaceChildren(createUiIcon(isLight ? 'moon' : 'sun'));

    root.dataset.pinned = isPinned ? 'true' : 'false';
    pinBtn.classList.toggle('is-active', isPinned);
    pinBtn.setAttribute('aria-pressed', isPinned ? 'true' : 'false');
    pinBtn.setAttribute(
      'aria-label',
      isPinned ? 'Unpin notch' : 'Pin notch open while scrolling',
    );
  };

  const renderAll = (): void => {
    syncHeaderControls();
    syncTabs();
    renderCollapsedPill();
    renderOverview();
    renderDrawer();
    renderAdvisor();
    renderProvidersSettings();
  };

  const resetDemoQuotas = (): void => {
    providers = providers.map((p, idx) => ({
      ...p,
      leftPct: PROVIDER_SEEDS[idx].leftPct,
      sparkline: [...PROVIDER_SEEDS[idx].sparkline],
    }));
    lastUpdatedText = 'Demo reset';
    renderAll();
  };

  const applyMetricMode = (next: StageMetricMode, syncStage: boolean): void => {
    if (metricMode === next) {
      return;
    }
    metricMode = next;
    renderAll();
    if (syncStage) {
      boundStage?.setMetricMode(next);
    }
  };

  const applyThemeMode = (next: StageThemeMode, syncStage: boolean): void => {
    if (themeMode === next) {
      return;
    }
    themeMode = next;
    renderAll();
    if (syncStage) {
      boundStage?.setThemeMode(next);
    }
  };

  const clearHoverTimers = (): void => {
    if (hoverEnterTimer !== null) {
      window.clearTimeout(hoverEnterTimer);
      hoverEnterTimer = null;
    }
    if (hoverLeaveTimer !== null) {
      window.clearTimeout(hoverLeaveTimer);
      hoverLeaveTimer = null;
    }
  };

  const setExpanded = (next: boolean): void => {
    clearHoverTimers();
    if (next && !hasInteracted) {
      hasInteracted = true;
    }
    if (isExpanded === next) {
      renderCollapsedPill();
      return;
    }

    isExpanded = next;
    root.dataset.expanded = next ? 'true' : 'false';
    collapsedBtn.setAttribute('aria-expanded', next ? 'true' : 'false');
    renderCollapsedPill();

    const reduced = prefersReducedMotion();

    if (next) {
      scrollYAtOpen = window.scrollY;
      expandedWrap.inert = false;
      gsap.set(expandedWrap, { visibility: 'visible', pointerEvents: 'auto' });

      if (reduced) {
        gsap.set(collapsedWrap, { opacity: 0, scale: 0.94, y: -4, pointerEvents: 'none' });
        gsap.set(expandedWrap, { opacity: 1, y: 0, scale: 1 });
        gsap.set(expandedShell, { clearProps: 'clipPath' });
      } else {
        gsap.to(collapsedWrap, {
          opacity: 0,
          scale: 0.94,
          y: -4,
          duration: 0.16,
          ease: 'power2.out',
          overwrite: 'auto',
          onComplete: () => {
            if (isExpanded) {
              collapsedWrap.style.pointerEvents = 'none';
            }
          },
        });
        gsap.to(expandedWrap, {
          opacity: 1,
          y: 0,
          scale: 1,
          duration: 0.24,
          ease: 'power3.out',
          overwrite: 'auto',
        });
        if (!expandedShell.style.clipPath) {
          gsap.set(expandedShell, { clipPath: 'inset(0 20% 88% 20% round 0 0 14px 14px)' });
        }
        gsap.to(expandedShell, {
          clipPath: 'inset(0 0% 0% 0% round 0 0 22px 22px)',
          duration: 0.24,
          ease: 'power3.out',
          overwrite: 'auto',
          onComplete: () => {
            if (isExpanded) {
              gsap.set(expandedShell, { clearProps: 'clipPath' });
            }
          },
        });
      }
      return;
    }

    collapsedWrap.style.pointerEvents = 'auto';
    if (reduced) {
      gsap.set(collapsedWrap, { opacity: 1, scale: 1, y: 0 });
      gsap.set(expandedWrap, {
        opacity: 0,
        y: -6,
        scale: 0.97,
        visibility: 'hidden',
        pointerEvents: 'none',
      });
      gsap.set(expandedShell, { clipPath: 'inset(0 20% 88% 20% round 0 0 14px 14px)' });
      expandedWrap.inert = true;
    } else {
      gsap.to(collapsedWrap, {
        opacity: 1,
        scale: 1,
        y: 0,
        duration: 0.2,
        ease: 'power3.out',
        overwrite: 'auto',
      });
      if (!expandedShell.style.clipPath) {
        gsap.set(expandedShell, { clipPath: 'inset(0 0% 0% 0% round 0 0 22px 22px)' });
      }
      gsap.to(expandedShell, {
        clipPath: 'inset(0 20% 88% 20% round 0 0 14px 14px)',
        duration: 0.22,
        ease: 'power3.out',
        overwrite: 'auto',
      });
      gsap.to(expandedWrap, {
        opacity: 0,
        y: -6,
        scale: 0.97,
        duration: 0.2,
        ease: 'power3.out',
        overwrite: 'auto',
        onComplete: () => {
          if (!isExpanded) {
            expandedWrap.style.visibility = 'hidden';
            expandedWrap.style.pointerEvents = 'none';
            expandedWrap.inert = true;
          }
        },
      });
    }
  };

  const triggerRefreshSweep = (): void => {
    const now = new Date();
    const hh = String(now.getHours()).padStart(2, '0');
    const mm = String(now.getMinutes()).padStart(2, '0');
    const ss = String(now.getSeconds()).padStart(2, '0');
    lastUpdatedText = `Synced ${hh}:${mm}:${ss}`;

    if (prefersReducedMotion()) {
      renderOverview();
      return;
    }

    gsap.killTweensOf([sweepFill, refreshIcon]);
    gsap.fromTo(
      sweepFill,
      { scaleX: 0, opacity: 1, transformOrigin: 'left center' },
      {
        scaleX: 1,
        duration: 0.44,
        ease: 'power2.out',
        overwrite: 'auto',
        onComplete: () => {
          gsap.to(sweepFill, {
            opacity: 0,
            duration: 0.18,
            ease: 'power2.out',
            overwrite: 'auto',
          });
          renderOverview();
        },
      },
    );
    gsap.fromTo(
      refreshIcon,
      { rotate: 0 },
      {
        rotate: 360,
        duration: 0.44,
        ease: 'power2.out',
        overwrite: 'auto',
      },
    );
  };

  // Wire header control buttons
  leftBtn.addEventListener('click', () => applyMetricMode('left', true));
  usedBtn.addEventListener('click', () => applyMetricMode('used', true));
  themeBtn.addEventListener('click', () =>
    applyThemeMode(themeMode === 'dark' ? 'light' : 'dark', true),
  );
  pinBtn.addEventListener('click', () => {
    isPinned = !isPinned;
    syncHeaderControls();
  });
  refreshBtn.addEventListener('click', () => triggerRefreshSweep());
  closeBtn.addEventListener('click', () => {
    isPinned = false;
    syncHeaderControls();
    setExpanded(false);
  });

  // Collapsed pill click toggles immediately
  const onCollapsedClick = (): void => {
    setExpanded(!isExpanded);
  };
  collapsedBtn.addEventListener('click', onCollapsedClick);
  cleanups.push(() => collapsedBtn.removeEventListener('click', onCollapsedClick));

  // Hover intent (desktop fine pointer only)
  const isFineHover = (): boolean =>
    typeof window.matchMedia === 'function' && window.matchMedia('(hover: hover) and (pointer: fine)').matches;

  const onPointerEnter = (ev: PointerEvent): void => {
    if (ev.pointerType !== 'mouse' || !isFineHover()) {
      return;
    }
    if (hoverLeaveTimer !== null) {
      window.clearTimeout(hoverLeaveTimer);
      hoverLeaveTimer = null;
    }
    if (isExpanded || hoverEnterTimer !== null) {
      return;
    }
    hoverEnterTimer = window.setTimeout(() => {
      hoverEnterTimer = null;
      setExpanded(true);
    }, HOVER_ENTER_MS);
  };

  const onPointerLeave = (ev: PointerEvent): void => {
    if (ev.pointerType !== 'mouse' || !isFineHover()) {
      return;
    }
    if (hoverEnterTimer !== null) {
      window.clearTimeout(hoverEnterTimer);
      hoverEnterTimer = null;
    }
    if (!isExpanded || isPinned) {
      return;
    }
    hoverLeaveTimer = window.setTimeout(() => {
      hoverLeaveTimer = null;
      setExpanded(false);
    }, HOVER_LEAVE_MS);
  };

  collapsedWrap.addEventListener('pointerenter', onPointerEnter);
  collapsedWrap.addEventListener('pointerleave', onPointerLeave);
  expandedWrap.addEventListener('pointerenter', onPointerEnter);
  expandedWrap.addEventListener('pointerleave', onPointerLeave);
  cleanups.push(() => {
    collapsedWrap.removeEventListener('pointerenter', onPointerEnter);
    collapsedWrap.removeEventListener('pointerleave', onPointerLeave);
    expandedWrap.removeEventListener('pointerenter', onPointerEnter);
    expandedWrap.removeEventListener('pointerleave', onPointerLeave);
  });

  // Outside click collapses when unpinned
  const onDocumentPointerDown = (ev: PointerEvent): void => {
    if (!isExpanded || isPinned) {
      return;
    }
    const target = ev.target as Node | null;
    if (target && root.contains(target)) {
      return;
    }
    setExpanded(false);
  };
  document.addEventListener('pointerdown', onDocumentPointerDown);
  cleanups.push(() => document.removeEventListener('pointerdown', onDocumentPointerDown));

  // Unpinned deck collapses gracefully if user scrolls far away while pointer isn't hovering it
  const onWindowScroll = (): void => {
    if (!isExpanded || isPinned) {
      return;
    }
    if (expandedWrap.matches(':hover')) {
      return;
    }
    if (Math.abs(window.scrollY - scrollYAtOpen) > 140) {
      setExpanded(false);
    }
  };
  window.addEventListener('scroll', onWindowScroll, { passive: true });
  cleanups.push(() => window.removeEventListener('scroll', onWindowScroll));

  // Global keyboard shortcuts: Alt+S, Ctrl/Cmd+Shift+U, Esc, R (when open)
  const onWindowKeyDown = (ev: KeyboardEvent): void => {
    if (isEditableTarget(ev.target)) {
      return;
    }

    const key = ev.key.toLowerCase();
    const isAltS = ev.altKey && !ev.ctrlKey && !ev.metaKey && !ev.shiftKey && key === 's';
    const isShiftU = (ev.ctrlKey || ev.metaKey) && ev.shiftKey && !ev.altKey && key === 'u';

    if (isAltS || isShiftU) {
      ev.preventDefault();
      setExpanded(!isExpanded);
      return;
    }

    if (ev.key === 'Escape' && isExpanded) {
      ev.preventDefault();
      setExpanded(false);
      collapsedBtn.focus();
      return;
    }

    if (isExpanded && key === 'r' && !ev.ctrlKey && !ev.metaKey && !ev.altKey && !ev.shiftKey) {
      ev.preventDefault();
      triggerRefreshSweep();
    }
  };
  window.addEventListener('keydown', onWindowKeyDown);
  cleanups.push(() => window.removeEventListener('keydown', onWindowKeyDown));

  renderAll();

  return {
    element: root,
    setActiveSection(section: NotchSectionId): void {
      if (activeSection === section) {
        return;
      }
      activeSection = section;
      renderCollapsedPill();
    },
    setShowcaseCaption(caption: string): void {
      if (showcaseCaption === caption) {
        return;
      }
      showcaseCaption = caption;
      if (activeSection === 'showcase') {
        renderCollapsedPill();
      }
    },
    setRouteContext(view: 'landing' | 'docs', nextDocsChapterTitle?: string): void {
      routeView = view;
      if (nextDocsChapterTitle) {
        docsChapterTitle = nextDocsChapterTitle;
      }
      renderCollapsedPill();
    },
    bindStage(stage: SkiveStageController | null): void {
      unbindStageListener?.();
      unbindStageListener = null;
      boundStage = stage;
      if (!stage) {
        return;
      }
      // Push current notch metric/theme down when re-mounting landing after docs
      stage.setMetricMode(metricMode);
      stage.setThemeMode(themeMode);
      unbindStageListener = stage.onStateChange((state) => {
        applyMetricMode(state.metric, false);
        applyThemeMode(state.theme, false);
      });
    },
    setMetricMode(metric: StageMetricMode): void {
      applyMetricMode(metric, true);
    },
    setThemeMode(theme: StageThemeMode): void {
      applyThemeMode(theme, true);
    },
    destroy(): void {
      clearHoverTimers();
      unbindStageListener?.();
      unbindStageListener = null;
      boundStage = null;
      gsap.killTweensOf([collapsedWrap, expandedWrap, expandedShell, sweepFill, refreshIcon]);
      for (const fn of cleanups) {
        fn();
      }
      cleanups.length = 0;
    },
  };
}
