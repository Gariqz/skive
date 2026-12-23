import {
  BENCHMARK_ENV,
  MACOS_BENCHMARK_ENV,
  MACOS_BENCHMARKS,
  WINDOWS_BENCHMARKS,
  type MacOsBenchTarget,
  type WindowsBenchTarget,
} from '../data/benchmarks';

type BenchScope = 'windows' | 'macos';
type WindowsMetricId =
  | 'priv_ws'
  | 'priv_commit'
  | 'footprint'
  | 'idle_cpu'
  | 'procs_threads';
type MacOsMetricId =
  | 'phys_fp'
  | 'rss'
  | 'footprint'
  | 'idle_cpu'
  | 'procs_threads';

interface MacOsMetricSpec {
  id: MacOsMetricId;
  label: string;
  description: string;
  getBarValue: (target: MacOsBenchTarget) => number;
  formatPrimary: (target: MacOsBenchTarget) => string;
  formatSecondary: (target: MacOsBenchTarget) => string;
}

const MACOS_METRICS: readonly MacOsMetricSpec[] = [
  {
    id: 'phys_fp',
    label: 'Physical Footprint (MB)',
    description:
      'Median Darwin ri_phys_footprint (Activity Monitor Memory metric) across three 60-second runs.',
    getBarValue: (t) => t.physFootprintMed,
    formatPrimary: (t) => `${t.physFootprintMed.toFixed(2)} MB`,
    formatSecondary: (t) =>
      `P95 ${t.physFootprintP95.toFixed(2)} MB · ${t.procsMed} ${t.procsMed === 1 ? 'proc' : 'procs'}`,
  },
  {
    id: 'rss',
    label: 'Resident RSS (MB)',
    description: 'Median ri_resident_size across the full recursive Mach process tree.',
    getBarValue: (t) => t.rssMed,
    formatPrimary: (t) => `${t.rssMed.toFixed(1)} MB`,
    formatSecondary: (t) =>
      `P95 ${t.rssP95.toFixed(1)} MB · Phys FP ${t.physFootprintMed.toFixed(2)} MB`,
  },
  {
    id: 'footprint',
    label: 'On-Disk Bundle (MB)',
    description: 'Extracted .app bundle footprint on disk alongside compressed archive size.',
    getBarValue: (t) => t.installedMb,
    formatPrimary: (t) => `${t.installedMb.toFixed(2)} MB`,
    formatSecondary: (t) =>
      `${t.downloadMb.toFixed(2)} MB archive · ${t.fileCount} ${t.fileCount === 1 ? 'file' : 'files'}`,
  },
  {
    id: 'idle_cpu',
    label: 'Idle CPU (60s)',
    description:
      'Median normalized CPU utilization from Mach user + system ticks during settled 60-second idle windows.',
    getBarValue: (t) => t.idleCpuPctMed,
    formatPrimary: (t) => `${t.idleCpuPctMed.toFixed(3)}%`,
    formatSecondary: (t) =>
      `Startup ${Math.round(t.startupCpuMsMed)} ms CPU · P95 ${t.idleCpuPctP95.toFixed(3)}%`,
  },
  {
    id: 'procs_threads',
    label: 'Process & Thread Count',
    description: 'Median active Mach threads (bar scale) and process count across the app tree.',
    getBarValue: (t) => t.threadsMed,
    formatPrimary: (t) =>
      `${t.procsMed} ${t.procsMed === 1 ? 'proc' : 'procs'} · ${t.threadsMed} thr`,
    formatSecondary: (t) =>
      t.fdExact
        ? `Max ${t.threadsMax} thr · ${t.fdsMed} open FDs`
        : `Max ${t.threadsMax} thr · ${t.fdsMed}† FD hint`,
  },
];

interface MetricSpec {
  id: WindowsMetricId;
  label: string;
  description: string;
  getBarValue: (target: WindowsBenchTarget) => number;
  formatPrimary: (target: WindowsBenchTarget) => string;
  formatSecondary: (target: WindowsBenchTarget) => string;
}

const WINDOWS_METRICS: readonly MetricSpec[] = [
  {
    id: 'priv_ws',
    label: 'Private WS RAM (MB)',
    description: 'Median private working set across three 60-second runs (lower uses less RAM).',
    getBarValue: (t) => t.privWsMed,
    formatPrimary: (t) => `${t.privWsMed.toFixed(1)} MB`,
    formatSecondary: (t) =>
      `P95 ${t.privWsP95.toFixed(1)} MB · ${t.procsMed} ${t.procsMed === 1 ? 'proc' : 'procs'}`,
  },
  {
    id: 'priv_commit',
    label: 'Private Commit (MB)',
    description: 'Median committed private virtual memory across the full process tree.',
    getBarValue: (t) => t.privCommitMed,
    formatPrimary: (t) => `${t.privCommitMed.toFixed(1)} MB`,
    formatSecondary: (t) =>
      `P95 ${t.privCommitP95.toFixed(1)} MB · Total WS ${t.totalWsMed.toFixed(1)} MB`,
  },
  {
    id: 'footprint',
    label: 'On-Disk Footprint (MB)',
    description: 'Extracted app directory footprint on disk alongside compressed download size.',
    getBarValue: (t) => t.installedMb,
    formatPrimary: (t) => `${t.installedMb.toFixed(2)} MB`,
    formatSecondary: (t) =>
      `${t.downloadMb.toFixed(2)} MB download · ${t.fileCount} ${t.fileCount === 1 ? 'file' : 'files'}`,
  },
  {
    id: 'idle_cpu',
    label: 'Idle CPU (60s)',
    description: 'Median normalized CPU utilization during settled 60-second idle windows.',
    getBarValue: (t) => t.idleCpuPctMed,
    formatPrimary: (t) => `${t.idleCpuPctMed.toFixed(3)}%`,
    formatSecondary: (t) =>
      `Startup ${Math.round(t.startupCpuMsMed)} ms CPU · P95 ${t.idleCpuPctP95.toFixed(3)}%`,
  },
  {
    id: 'procs_threads',
    label: 'Process & Thread Count',
    description: 'Median active OS threads (bar scale) and process count across the app tree.',
    getBarValue: (t) => t.threadsMed,
    formatPrimary: (t) =>
      `${t.procsMed} ${t.procsMed === 1 ? 'proc' : 'procs'} · ${t.threadsMed} thr`,
    formatSecondary: (t) => `Max ${t.threadsMax} thr · ${t.handlesMed} handles`,
  },
];

function createSvgIcon(kind: 'chevron' | 'copy' | 'check' | 'external'): SVGSVGElement {
  const ns = 'http://www.w3.org/2000/svg';
  const svg = document.createElementNS(ns, 'svg');
  svg.setAttribute('viewBox', '0 0 16 16');
  svg.setAttribute('width', '14');
  svg.setAttribute('height', '14');
  svg.setAttribute('fill', 'none');
  svg.setAttribute('stroke', 'currentColor');
  svg.setAttribute('stroke-width', '1.5');
  svg.setAttribute('stroke-linecap', 'round');
  svg.setAttribute('stroke-linejoin', 'round');
  svg.setAttribute('aria-hidden', 'true');

  if (kind === 'chevron') {
    const path = document.createElementNS(ns, 'path');
    path.setAttribute('d', 'M5.5 3.5L10.5 8L5.5 12.5');
    svg.append(path);
    return svg;
  }

  if (kind === 'check') {
    const path = document.createElementNS(ns, 'path');
    path.setAttribute('d', 'M3.2 8.4L6.4 11.6L12.8 4.8');
    svg.append(path);
    return svg;
  }

  if (kind === 'external') {
    const box = document.createElementNS(ns, 'path');
    box.setAttribute('d', 'M6.5 3.5H3.5A1 1 0 0 0 2.5 4.5V12.5A1 1 0 0 0 3.5 13.5H11.5A1 1 0 0 0 12.5 12.5V9.5');
    const arrow = document.createElementNS(ns, 'path');
    arrow.setAttribute('d', 'M9 2.5H13.5V7M13.5 2.5L7.5 8.5');
    svg.append(box, arrow);
    return svg;
  }

  const back = document.createElementNS(ns, 'rect');
  back.setAttribute('x', '5.5');
  back.setAttribute('y', '5.5');
  back.setAttribute('width', '8');
  back.setAttribute('height', '8');
  back.setAttribute('rx', '1.5');
  const front = document.createElementNS(ns, 'path');
  front.setAttribute(
    'd',
    'M10.5 5.5V3.75A1.25 1.25 0 0 0 9.25 2.5H3.75A1.25 1.25 0 0 0 2.5 3.75V9.25A1.25 1.25 0 0 0 3.75 10.5H5.5',
  );
  svg.append(back, front);
  return svg;
}

async function copyString(text: string): Promise<boolean> {
  try {
    if (typeof navigator !== 'undefined' && navigator.clipboard && navigator.clipboard.writeText) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
    // Fallback below
  }
  if (typeof document === 'undefined') {
    return false;
  }
  const area = document.createElement('textarea');
  area.value = text;
  area.setAttribute('readonly', '');
  area.style.position = 'fixed';
  area.style.opacity = '0';
  area.style.pointerEvents = 'none';
  document.body.appendChild(area);
  area.select();
  let ok = false;
  try {
    ok = document.execCommand('copy');
  } catch {
    ok = false;
  }
  document.body.removeChild(area);
  return ok;
}

function formatProvidersTag(raw: string): string {
  if (raw.includes('(')) {
    const [countPart, rest] = raw.split(' ', 2);
    const unit = countPart === '1' ? 'provider' : 'providers';
    return `${countPart} ${unit} ${rest}`.trim();
  }
  return raw === '1' ? '1 provider' : `${raw} providers`;
}

export interface BenchmarksSectionHandle {
  element: HTMLElement;
  destroy: () => void;
}

export function createBenchmarksSection(): BenchmarksSectionHandle {
  let activeScope: BenchScope = 'windows';
  let activeMetricId: WindowsMetricId = 'priv_ws';

  const cleanups: Array<() => void> = [];
  const copyTimers = new Map<HTMLButtonElement, number>();

  const registerListener = <K extends keyof HTMLElementEventMap>(
    el: HTMLElement,
    type: K,
    handler: (ev: HTMLElementEventMap[K]) => void,
  ): void => {
    el.addEventListener(type, handler);
    cleanups.push(() => el.removeEventListener(type, handler));
  };

  const section = document.createElement('section');
  section.id = 'benchmarks';
  section.className = 'bench-section';
  section.setAttribute('aria-labelledby', 'benchmarks-heading');

  const container = document.createElement('div');
  container.className = 'container';

  const head = document.createElement('div');
  head.className = 'section-head';

  const headCopy = document.createElement('div');
  headCopy.className = 'section-head-copy';

  const h2 = document.createElement('h2');
  h2.id = 'benchmarks-heading';
  h2.className = 'section-title';
  h2.textContent = 'Measured on Windows 11 and macOS';

  const lead = document.createElement('p');
  lead.className = 'section-lead';
  lead.textContent =
    'Three 60-second cold-idle runs per app across full process trees: Ryzen 7 9700X (Windows 11) and Apple M1 Virtual (macOS 26.7.3).';

  headCopy.append(h2, lead);

  const scopeGroup = document.createElement('div');
  scopeGroup.className = 'pill-group bench-scope-pills';
  scopeGroup.setAttribute('role', 'group');
  scopeGroup.setAttribute('aria-label', 'Benchmark platform scope');

  const scopeButtons = new Map<BenchScope, HTMLButtonElement>();
  const scopeOptions: ReadonlyArray<{ id: BenchScope; label: string }> = [
    { id: 'windows', label: 'Windows x64 Telemetry' },
    { id: 'macos', label: 'macOS Apple Silicon' },
  ];

  for (const option of scopeOptions) {
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'pill-btn';
    btn.textContent = option.label;
    const isSelected = option.id === activeScope;
    btn.classList.toggle('is-active', isSelected);
    btn.setAttribute('aria-pressed', isSelected ? 'true' : 'false');

    registerListener(btn, 'click', () => {
      if (activeScope === option.id) {
        return;
      }
      activeScope = option.id;
      syncScopeState();
    });

    scopeButtons.set(option.id, btn);
    scopeGroup.append(btn);
  }

  head.append(headCopy, scopeGroup);

  // Windows Telemetry View
  const windowsView = document.createElement('div');
  windowsView.className = 'bench-view';

  const windowsPanel = document.createElement('div');
  windowsPanel.className = 'glass-panel bench-panel';

  const panelToolbar = document.createElement('div');
  panelToolbar.className = 'bench-panel-toolbar';

  const metricGroup = document.createElement('div');
  metricGroup.className = 'pill-group bench-metric-pills';
  metricGroup.setAttribute('role', 'group');
  metricGroup.setAttribute('aria-label', 'Select Windows benchmark metric');

  const metricButtons = new Map<WindowsMetricId, HTMLButtonElement>();
  for (const metric of WINDOWS_METRICS) {
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'pill-btn';
    btn.textContent = metric.label;
    const isSelected = metric.id === activeMetricId;
    btn.classList.toggle('is-active', isSelected);
    btn.setAttribute('aria-pressed', isSelected ? 'true' : 'false');

    registerListener(btn, 'click', () => {
      if (activeMetricId === metric.id) {
        return;
      }
      activeMetricId = metric.id;
      renderWindowsMetric();
    });

    metricButtons.set(metric.id, btn);
    metricGroup.append(btn);
  }

  const metricContext = document.createElement('div');
  metricContext.className = 'bench-metric-context';
  const metricDesc = document.createElement('p');
  metricDesc.className = 'bench-metric-desc';
  const metricScale = document.createElement('span');
  metricScale.className = 'bench-metric-scale tnum';
  metricScale.textContent = `${BENCHMARK_ENV.runsPerTarget} x ${BENCHMARK_ENV.sampleWindowSeconds} s · ${BENCHMARK_ENV.sampleIntervalMs} ms interval`;
  metricContext.append(metricDesc, metricScale);

  panelToolbar.append(metricGroup, metricContext);

  const chartList = document.createElement('div');
  chartList.className = 'bench-chart';
  chartList.setAttribute('role', 'list');
  chartList.setAttribute('aria-label', 'Windows telemetry comparison');

  const rowHandles = new Map<
    string,
    {
      target: WindowsBenchTarget;
      fill: HTMLDivElement;
      primaryFig: HTMLSpanElement;
      secondaryFig: HTMLSpanElement;
    }
  >();

  for (const target of WINDOWS_BENCHMARKS) {
    const row = document.createElement('div');
    row.className = target.highlight ? 'bench-row is-highlight' : 'bench-row';
    row.setAttribute('role', 'listitem');

    const meta = document.createElement('div');
    meta.className = 'bench-row-meta';

    const rowHead = document.createElement('div');
    rowHead.className = 'bench-row-head';

    const nameLink = document.createElement('a');
    nameLink.className = 'bench-app-name';
    nameLink.href = target.repoUrl;
    nameLink.target = '_blank';
    nameLink.rel = 'noopener noreferrer';
    nameLink.textContent = target.name;

    const versionBadge = document.createElement('span');
    versionBadge.className = 'bench-version tnum';
    versionBadge.textContent = target.version;

    rowHead.append(nameLink, versionBadge);

    const rowSub = document.createElement('div');
    rowSub.className = 'bench-row-sub';

    const stackTag = document.createElement('span');
    stackTag.className = 'bench-stack';
    stackTag.textContent = target.stack;

    const provTag = document.createElement('span');
    provTag.className = 'bench-providers tnum';
    provTag.textContent = formatProvidersTag(target.providersSupported);

    rowSub.append(stackTag, provTag);
    meta.append(rowHead, rowSub);

    const meter = document.createElement('div');
    meter.className = 'bench-row-meter';

    const track = document.createElement('div');
    track.className = 'bench-track';
    track.setAttribute('aria-hidden', 'true');

    const fill = document.createElement('div');
    fill.className = target.highlight ? 'bench-fill is-skive' : 'bench-fill is-peer';
    fill.style.width = '0%';
    track.append(fill);
    meter.append(track);

    const figures = document.createElement('div');
    figures.className = 'bench-row-figures';

    const primaryFig = document.createElement('span');
    primaryFig.className = 'bench-primary-fig tnum';

    const secondaryFig = document.createElement('span');
    secondaryFig.className = 'bench-secondary-fig tnum';

    figures.append(primaryFig, secondaryFig);

    row.append(meta, meter, figures);
    chartList.append(row);

    rowHandles.set(target.slug, {
      target,
      fill,
      primaryFig,
      secondaryFig,
    });
  }

  windowsPanel.append(panelToolbar, chartList);

  // Interactive Disclosure (<details class="bench-disclosure">)
  const disclosure = document.createElement('details');
  disclosure.className = 'bench-disclosure';

  const summary = document.createElement('summary');
  summary.className = 'bench-disclosure-summary';

  const summaryLeft = document.createElement('span');
  summaryLeft.className = 'bench-disclosure-title';
  const summaryChevron = createSvgIcon('chevron');
  summaryChevron.classList.add('bench-disclosure-chevron');
  const summaryLabel = document.createElement('span');
  summaryLabel.textContent =
    'Run 1 to Run 3 breakdown, hardware environment, and SHA-256 digests';
  summaryLeft.append(summaryChevron, summaryLabel);

  const summaryRight = document.createElement('span');
  summaryRight.className = 'bench-disclosure-meta tnum';
  summaryRight.textContent = '21 runs · 6 artifacts';

  summary.append(summaryLeft, summaryRight);

  const disclosureBody = document.createElement('div');
  disclosureBody.className = 'bench-disclosure-body';

  // Hardware & Methodology summary
  const envCard = document.createElement('div');
  envCard.className = 'bench-env-card';

  const envSpec = document.createElement('p');
  envSpec.className = 'bench-env-spec tnum';
  envSpec.textContent = `${BENCHMARK_ENV.os} Build ${BENCHMARK_ENV.osBuild} · ${BENCHMARK_ENV.cpu} · ${BENCHMARK_ENV.ramGb.toFixed(1)} GB RAM`;

  const envDetail = document.createElement('p');
  envDetail.className = 'bench-env-detail';
  envDetail.textContent = `${BENCHMARK_ENV.physicalCores} cores / ${BENCHMARK_ENV.logicalCores} threads · ${BENCHMARK_ENV.gpu} · ${BENCHMARK_ENV.stateMode} (${BENCHMARK_ENV.warmupSeconds} s warmup, ${BENCHMARK_ENV.sampleWindowSeconds} s window, ${BENCHMARK_ENV.sampleIntervalMs} ms sampling).`;

  const envLinks = document.createElement('div');
  envLinks.className = 'bench-env-links';

  const methodLink = document.createElement('a');
  methodLink.href = BENCHMARK_ENV.methodologyUrl;
  methodLink.target = '_blank';
  methodLink.rel = 'noopener noreferrer';
  methodLink.append(
    Object.assign(document.createElement('span'), { textContent: 'METHODOLOGY.md' }),
    createSvgIcon('external'),
  );

  const jsonLink = document.createElement('a');
  jsonLink.href = BENCHMARK_ENV.resultsJsonUrl;
  jsonLink.target = '_blank';
  jsonLink.rel = 'noopener noreferrer';
  jsonLink.append(
    Object.assign(document.createElement('span'), { textContent: 'results-windows-x64.json' }),
    createSvgIcon('external'),
  );

  envLinks.append(methodLink, jsonLink);
  envCard.append(envSpec, envDetail, envLinks);

  // Full Run 1 / Run 2 / Run 3 Table
  const tableWrap = document.createElement('div');
  tableWrap.className = 'bench-table-wrap';

  const table = document.createElement('table');
  table.className = 'bench-table';

  const thead = document.createElement('thead');
  const headRow = document.createElement('tr');
  const headers: ReadonlyArray<{ label: string; numeric: boolean }> = [
    { label: 'Target', numeric: false },
    { label: 'Run', numeric: false },
    { label: 'Priv WS', numeric: true },
    { label: 'Priv Commit', numeric: true },
    { label: 'Idle CPU', numeric: true },
    { label: 'Startup CPU', numeric: true },
    { label: 'Procs / Thr / Handles', numeric: true },
    { label: 'Samples', numeric: true },
  ];

  for (const col of headers) {
    const th = document.createElement('th');
    th.scope = 'col';
    th.textContent = col.label;
    if (col.numeric) {
      th.className = 'is-num';
    }
    headRow.append(th);
  }
  thead.append(headRow);

  const tbody = document.createElement('tbody');
  for (const target of WINDOWS_BENCHMARKS) {
    target.runs.forEach((run, idx) => {
      const tr = document.createElement('tr');
      if (idx === 0) {
        tr.classList.add('is-group-start');
      }
      if (target.highlight) {
        tr.classList.add('is-skive-row');
      }

      const tdTarget = document.createElement('td');
      tdTarget.className = 'bench-table-target';
      tdTarget.textContent = idx === 0 ? `${target.name} ${target.version}` : '';

      const tdRun = document.createElement('td');
      tdRun.className = 'tnum';
      tdRun.textContent = run.collapseState
        ? `Run ${run.run} (${run.collapseState})`
        : `Run ${run.run}`;

      const tdWs = document.createElement('td');
      tdWs.className = 'is-num tnum';
      tdWs.textContent = `${run.privWsMed.toFixed(1)} MB`;

      const tdCommit = document.createElement('td');
      tdCommit.className = 'is-num tnum';
      tdCommit.textContent = `${run.privCommitMed.toFixed(1)} MB`;

      const tdIdle = document.createElement('td');
      tdIdle.className = 'is-num tnum';
      tdIdle.textContent = `${run.idleCpuPct.toFixed(4)}%`;

      const tdStartup = document.createElement('td');
      tdStartup.className = 'is-num tnum';
      tdStartup.textContent = `${run.startupCpuMs.toFixed(1)} ms`;

      const tdTree = document.createElement('td');
      tdTree.className = 'is-num tnum';
      tdTree.textContent = `${run.procsMed} / ${run.threadsMed} / ${run.handlesMed}`;

      const tdSamples = document.createElement('td');
      tdSamples.className = 'is-num tnum';
      tdSamples.textContent = `${run.samples}`;

      tr.append(tdTarget, tdRun, tdWs, tdCommit, tdIdle, tdStartup, tdTree, tdSamples);
      tbody.append(tr);
    });
  }

  table.append(thead, tbody);
  tableWrap.append(table);

  // Artifact SHA-256 list
  const shaBlock = document.createElement('div');
  shaBlock.className = 'bench-sha-block';

  const shaTitle = document.createElement('h3');
  shaTitle.className = 'bench-sha-heading';
  shaTitle.textContent = 'Measured artifact SHA-256 digests';

  const shaList = document.createElement('ul');
  shaList.className = 'bench-sha-list';

  const seenArtifacts = new Set<string>();
  for (const target of WINDOWS_BENCHMARKS) {
    const key = `${target.filename}:${target.sha256}`;
    if (seenArtifacts.has(key)) {
      continue;
    }
    seenArtifacts.add(key);

    const item = document.createElement('li');
    item.className = 'bench-sha-item';

    const metaRow = document.createElement('div');
    metaRow.className = 'bench-sha-meta';

    const artifactLink = document.createElement('a');
    artifactLink.href = target.artifactUrl;
    artifactLink.target = '_blank';
    artifactLink.rel = 'noopener noreferrer';
    artifactLink.textContent = target.filename;

    const sizeTag = document.createElement('span');
    sizeTag.className = 'bench-sha-size tnum';
    sizeTag.textContent = `${target.downloadMb.toFixed(2)} MB download · ${target.installedMb.toFixed(2)} MB on disk`;

    metaRow.append(artifactLink, sizeTag);

    const hashRow = document.createElement('div');
    hashRow.className = 'bench-sha-hash-row';

    const hashCode = document.createElement('code');
    hashCode.className = 'tnum';
    hashCode.textContent = target.sha256;

    const copyBtn = document.createElement('button');
    copyBtn.type = 'button';
    copyBtn.className = 'pe-copy-btn';
    copyBtn.setAttribute('aria-label', `Copy SHA-256 for ${target.filename}`);

    const setCopyUi = (copied: boolean): void => {
      copyBtn.replaceChildren(
        createSvgIcon(copied ? 'check' : 'copy'),
        Object.assign(document.createElement('span'), {
          textContent: copied ? 'Copied' : 'Copy',
        }),
      );
      copyBtn.dataset.copied = copied ? 'true' : 'false';
    };

    setCopyUi(false);

    registerListener(copyBtn, 'click', () => {
      void copyString(target.sha256).then((ok) => {
        if (!ok) {
          return;
        }
        const prev = copyTimers.get(copyBtn);
        if (prev !== undefined) {
          window.clearTimeout(prev);
        }
        setCopyUi(true);
        const timer = window.setTimeout(() => {
          copyTimers.delete(copyBtn);
          setCopyUi(false);
        }, 1800);
        copyTimers.set(copyBtn, timer);
      });
    });

    hashRow.append(hashCode, copyBtn);
    item.append(metaRow, hashRow);
    shaList.append(item);
  }

  shaBlock.append(shaTitle, shaList);
  disclosureBody.append(envCard, tableWrap, shaBlock);
  disclosure.append(summary, disclosureBody);

  windowsView.append(windowsPanel, disclosure);

  // Technical Report PDF download bar
  const reportBar = document.createElement('div');
  reportBar.className = 'bench-report-bar';

  const reportCopy = document.createElement('div');
  reportCopy.className = 'bench-report-copy';

  const reportTitle = document.createElement('span');
  reportTitle.className = 'bench-report-title';
  reportTitle.textContent = 'Technical Report · SKV-TR-2026-04';

  const reportMeta = document.createElement('span');
  reportMeta.className = 'bench-report-meta';
  reportMeta.textContent = '15 pages · 273 KB · US Letter · Monochrome Times New Roman · Windows + macOS raw data';

  reportCopy.append(reportTitle, reportMeta);

  const reportBtn = document.createElement('a');
  reportBtn.className = 'bench-report-btn';
  reportBtn.href = '/benchmarks/Skive-v0.4.0-Benchmark-Methodology.pdf';
  reportBtn.target = '_blank';
  reportBtn.rel = 'noopener noreferrer';
  reportBtn.append(
    Object.assign(document.createElement('span'), { textContent: 'Download PDF Report' }),
    createSvgIcon('external'),
  );

  reportBar.append(reportCopy, reportBtn);

  // macOS Apple Silicon Empirical Telemetry View
  let activeMacMetricId: MacOsMetricId = 'phys_fp';

  const macosView = document.createElement('div');
  macosView.className = 'bench-view';
  macosView.hidden = true;

  const macosNote = document.createElement('div');
  macosNote.className = 'glass-card bench-macos-note';

  const noteTitle = document.createElement('h3');
  noteTitle.textContent = 'Measured natively on macOS 26.7.3 (arm64)';

  const noteBody = document.createElement('p');
  noteBody.textContent =
    'All six macOS targets were sampled via libproc proc_pid_rusage(RUSAGE_INFO_V2) on an Apple M1 (Virtual) runner with an active Aqua session. Primary memory uses ri_phys_footprint (Activity Monitor Memory metric).';

  const noteScope = document.createElement('p');
  noteScope.className = 'bench-macos-scope';
  noteScope.textContent =
    'Kernel memory accounting differs between Windows (WorkingSetPrivate) and Darwin (ri_phys_footprint); metrics are never extrapolated across operating systems.';

  macosNote.append(noteTitle, noteBody, noteScope);

  const macosPanel = document.createElement('div');
  macosPanel.className = 'glass-panel bench-panel';

  const macosToolbar = document.createElement('div');
  macosToolbar.className = 'bench-panel-toolbar';

  const macMetricGroup = document.createElement('div');
  macMetricGroup.className = 'pill-group bench-metric-pills';
  macMetricGroup.setAttribute('role', 'group');
  macMetricGroup.setAttribute('aria-label', 'Select macOS benchmark metric');

  const macMetricButtons = new Map<MacOsMetricId, HTMLButtonElement>();
  const macMetricDesc = document.createElement('p');
  macMetricDesc.className = 'bench-metric-desc';

  const macRowHandles = new Map<
    string,
    {
      target: MacOsBenchTarget;
      fill: HTMLDivElement;
      primaryFig: HTMLSpanElement;
      secondaryFig: HTMLSpanElement;
    }
  >();

  const renderMacMetric = (): void => {
    const metric =
      MACOS_METRICS.find((m) => m.id === activeMacMetricId) ?? MACOS_METRICS[0];

    for (const [id, btn] of macMetricButtons.entries()) {
      const active = id === metric.id;
      btn.classList.toggle('is-active', active);
      btn.setAttribute('aria-pressed', active ? 'true' : 'false');
    }

    macMetricDesc.textContent = metric.description;

    const maxVal = Math.max(
      ...MACOS_BENCHMARKS.map((target) => metric.getBarValue(target)),
      0.0001,
    );

    for (const handle of macRowHandles.values()) {
      const val = metric.getBarValue(handle.target);
      const pct = val <= 0 ? 0 : Math.max(2, Math.min(100, (val / maxVal) * 100));
      handle.fill.style.width = `${pct.toFixed(2)}%`;
      handle.primaryFig.textContent = metric.formatPrimary(handle.target);
      handle.secondaryFig.textContent = metric.formatSecondary(handle.target);
    }
  };

  for (const metric of MACOS_METRICS) {
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'pill-btn';
    btn.textContent = metric.label;
    const isSelected = metric.id === activeMacMetricId;
    btn.classList.toggle('is-active', isSelected);
    btn.setAttribute('aria-pressed', isSelected ? 'true' : 'false');

    registerListener(btn, 'click', () => {
      if (activeMacMetricId === metric.id) {
        return;
      }
      activeMacMetricId = metric.id;
      renderMacMetric();
    });

    macMetricButtons.set(metric.id, btn);
    macMetricGroup.append(btn);
  }

  const macosToolbarContext = document.createElement('div');
  macosToolbarContext.className = 'bench-metric-context';
  const macosToolbarUnit = document.createElement('span');
  macosToolbarUnit.className = 'bench-metric-scale tnum';
  macosToolbarUnit.textContent = `${MACOS_BENCHMARK_ENV.runsPerTarget} x ${MACOS_BENCHMARK_ENV.sampleWindowSeconds} s · ${MACOS_BENCHMARK_ENV.sampleIntervalMs} ms interval`;
  macosToolbarContext.append(macMetricDesc, macosToolbarUnit);
  macosToolbar.append(macMetricGroup, macosToolbarContext);

  const macosList = document.createElement('div');
  macosList.className = 'bench-chart';
  macosList.setAttribute('role', 'list');
  macosList.setAttribute('aria-label', 'macOS Apple Silicon telemetry comparison');

  for (const target of MACOS_BENCHMARKS) {
    const row = document.createElement('div');
    row.className = target.highlight ? 'bench-row is-highlight' : 'bench-row';
    row.setAttribute('role', 'listitem');

    const meta = document.createElement('div');
    meta.className = 'bench-row-meta';

    const rowHead = document.createElement('div');
    rowHead.className = 'bench-row-head';

    const nameLink = document.createElement('a');
    nameLink.className = 'bench-app-name';
    nameLink.href = target.repoUrl;
    nameLink.target = '_blank';
    nameLink.rel = 'noopener noreferrer';
    nameLink.textContent = target.name;

    const ver = document.createElement('span');
    ver.className = 'bench-version tnum';
    ver.textContent = target.version;

    rowHead.append(nameLink, ver);

    const rowSub = document.createElement('div');
    rowSub.className = 'bench-row-sub';

    const stackTag = document.createElement('span');
    stackTag.className = 'bench-stack';
    stackTag.textContent = target.stack;

    const scopeTag = document.createElement('span');
    scopeTag.className = 'bench-providers tnum';
    scopeTag.textContent = formatProvidersTag(target.providersSupported);

    rowSub.append(stackTag, scopeTag);
    meta.append(rowHead, rowSub);

    const meter = document.createElement('div');
    meter.className = 'bench-row-meter';

    const track = document.createElement('div');
    track.className = 'bench-track';
    track.setAttribute('aria-hidden', 'true');

    const fill = document.createElement('div');
    fill.className = target.highlight ? 'bench-fill is-skive' : 'bench-fill is-peer';
    fill.style.width = '0%';
    track.append(fill);
    meter.append(track);

    const figures = document.createElement('div');
    figures.className = 'bench-row-figures';

    const primaryFig = document.createElement('span');
    primaryFig.className = 'bench-primary-fig tnum';

    const secondaryFig = document.createElement('span');
    secondaryFig.className = 'bench-secondary-fig tnum';

    figures.append(primaryFig, secondaryFig);
    row.append(meta, meter, figures);
    macosList.append(row);

    macRowHandles.set(target.slug, {
      target,
      fill,
      primaryFig,
      secondaryFig,
    });
  }

  macosPanel.append(macosToolbar, macosList);

  // macOS Disclosure (<details>)
  const macDisclosure = document.createElement('details');
  macDisclosure.className = 'bench-disclosure';

  const macSummary = document.createElement('summary');
  macSummary.className = 'bench-disclosure-summary';
  const macSumLeft = document.createElement('span');
  macSumLeft.className = 'bench-disclosure-title';
  const macChev = createSvgIcon('chevron');
  macChev.classList.add('bench-disclosure-chevron');
  macSumLeft.append(
    macChev,
    Object.assign(document.createElement('span'), {
      textContent: 'Run 1 to Run 3 breakdown, Apple Silicon environment, and SHA-256 digests',
    }),
  );
  const macSumRight = document.createElement('span');
  macSumRight.className = 'bench-disclosure-meta tnum';
  macSumRight.textContent = '18 runs · 5 artifacts';
  macSummary.append(macSumLeft, macSumRight);

  const macDiscBody = document.createElement('div');
  macDiscBody.className = 'bench-disclosure-body';

  const macEnvCard = document.createElement('div');
  macEnvCard.className = 'bench-env-card';

  const macEnvSpec = document.createElement('p');
  macEnvSpec.className = 'bench-env-spec tnum';
  macEnvSpec.textContent = `${MACOS_BENCHMARK_ENV.os} Build ${MACOS_BENCHMARK_ENV.osBuild} (${MACOS_BENCHMARK_ENV.arch}) · ${MACOS_BENCHMARK_ENV.cpu} · ${MACOS_BENCHMARK_ENV.ramGb.toFixed(1)} GB RAM`;

  const macEnvDetail = document.createElement('p');
  macEnvDetail.className = 'bench-env-detail';
  macEnvDetail.textContent = `${MACOS_BENCHMARK_ENV.physicalCores} cores / ${MACOS_BENCHMARK_ENV.logicalCores} threads · ${MACOS_BENCHMARK_ENV.sessionManager} session. ${MACOS_BENCHMARK_ENV.fdNote}`;

  const macEnvLinks = document.createElement('div');
  macEnvLinks.className = 'bench-env-links';
  const macMethodLink = document.createElement('a');
  macMethodLink.href = MACOS_BENCHMARK_ENV.methodologyUrl;
  macMethodLink.target = '_blank';
  macMethodLink.rel = 'noopener noreferrer';
  macMethodLink.append(
    Object.assign(document.createElement('span'), { textContent: 'METHODOLOGY.md' }),
    createSvgIcon('external'),
  );
  const macJsonLink = document.createElement('a');
  macJsonLink.href = MACOS_BENCHMARK_ENV.resultsJsonUrl;
  macJsonLink.target = '_blank';
  macJsonLink.rel = 'noopener noreferrer';
  macJsonLink.append(
    Object.assign(document.createElement('span'), { textContent: 'results-macos-arm64.json' }),
    createSvgIcon('external'),
  );
  macEnvLinks.append(macMethodLink, macJsonLink);
  macEnvCard.append(macEnvSpec, macEnvDetail, macEnvLinks);

  const macTableWrap = document.createElement('div');
  macTableWrap.className = 'bench-table-wrap';
  const macTable = document.createElement('table');
  macTable.className = 'bench-table';
  const macThead = document.createElement('thead');
  const macHeadRow = document.createElement('tr');
  for (const col of [
    { label: 'Target', numeric: false },
    { label: 'Run', numeric: false },
    { label: 'Phys FP', numeric: true },
    { label: 'RSS', numeric: true },
    { label: 'Idle CPU', numeric: true },
    { label: 'Startup CPU', numeric: true },
    { label: 'Procs / Thr / FDs†', numeric: true },
    { label: 'Samples', numeric: true },
  ]) {
    const th = document.createElement('th');
    th.scope = 'col';
    th.textContent = col.label;
    if (col.numeric) {
      th.className = 'is-num';
    }
    macHeadRow.append(th);
  }
  macThead.append(macHeadRow);

  const macTbody = document.createElement('tbody');
  for (const target of MACOS_BENCHMARKS) {
    target.runs.forEach((run, idx) => {
      const tr = document.createElement('tr');
      if (idx === 0) {
        tr.classList.add('is-group-start');
      }
      if (target.highlight) {
        tr.classList.add('is-skive-row');
      }
      const tdTarget = document.createElement('td');
      tdTarget.className = 'bench-table-target';
      tdTarget.textContent = idx === 0 ? `${target.name} ${target.version}` : '';
      const tdRun = document.createElement('td');
      tdRun.className = 'tnum';
      tdRun.textContent = run.panelState ? `Run ${run.run} (${run.panelState})` : `Run ${run.run}`;
      const tdPf = document.createElement('td');
      tdPf.className = 'is-num tnum';
      tdPf.textContent = `${run.physFootprintMed.toFixed(2)} MB`;
      const tdRss = document.createElement('td');
      tdRss.className = 'is-num tnum';
      tdRss.textContent = `${run.rssMed.toFixed(1)} MB`;
      const tdIdle = document.createElement('td');
      tdIdle.className = 'is-num tnum';
      tdIdle.textContent = `${run.idleCpuPct.toFixed(4)}%`;
      const tdStart = document.createElement('td');
      tdStart.className = 'is-num tnum';
      tdStart.textContent = `${run.startupCpuMs.toFixed(1)} ms`;
      const tdTree = document.createElement('td');
      tdTree.className = 'is-num tnum';
      tdTree.textContent = target.fdExact
        ? `${run.procsMed} / ${run.threadsMed} / ${run.fdsMed}`
        : `${run.procsMed} / ${run.threadsMed} / ${run.fdsMed}†`;
      const tdSamples = document.createElement('td');
      tdSamples.className = 'is-num tnum';
      tdSamples.textContent = `${run.samples}`;
      tr.append(tdTarget, tdRun, tdPf, tdRss, tdIdle, tdStart, tdTree, tdSamples);
      macTbody.append(tr);
    });
  }
  macTable.append(macThead, macTbody);
  macTableWrap.append(macTable);

  const macShaBlock = document.createElement('div');
  macShaBlock.className = 'bench-sha-block';
  const macShaTitle = document.createElement('h3');
  macShaTitle.className = 'bench-sha-heading';
  macShaTitle.textContent = 'Measured macOS artifact SHA-256 digests';
  const macShaList = document.createElement('ul');
  macShaList.className = 'bench-sha-list';

  const seenMac = new Set<string>();
  for (const target of MACOS_BENCHMARKS) {
    const key = `${target.filename}:${target.sha256}`;
    if (seenMac.has(key)) {
      continue;
    }
    seenMac.add(key);
    const item = document.createElement('li');
    item.className = 'bench-sha-item';
    const metaRow = document.createElement('div');
    metaRow.className = 'bench-sha-meta';
    const artifactLink = document.createElement('a');
    artifactLink.href = target.artifactUrl;
    artifactLink.target = '_blank';
    artifactLink.rel = 'noopener noreferrer';
    artifactLink.textContent = target.filename;
    const sizeTag = document.createElement('span');
    sizeTag.className = 'bench-sha-size tnum';
    sizeTag.textContent = `${target.downloadMb.toFixed(2)} MB archive · ${target.installedMb.toFixed(2)} MB .app`;
    metaRow.append(artifactLink, sizeTag);
    const hashRow = document.createElement('div');
    hashRow.className = 'bench-sha-hash-row';
    const hashCode = document.createElement('code');
    hashCode.className = 'tnum';
    hashCode.textContent = target.sha256;
    const copyBtn = document.createElement('button');
    copyBtn.type = 'button';
    copyBtn.className = 'pe-copy-btn';
    copyBtn.setAttribute('aria-label', `Copy SHA-256 for ${target.filename}`);
    const setCopyUi = (copied: boolean): void => {
      copyBtn.replaceChildren(
        createSvgIcon(copied ? 'check' : 'copy'),
        Object.assign(document.createElement('span'), {
          textContent: copied ? 'Copied' : 'Copy',
        }),
      );
      copyBtn.dataset.copied = copied ? 'true' : 'false';
    };
    setCopyUi(false);
    registerListener(copyBtn, 'click', () => {
      void copyString(target.sha256).then((ok) => {
        if (!ok) {
          return;
        }
        const prev = copyTimers.get(copyBtn);
        if (prev !== undefined) {
          window.clearTimeout(prev);
        }
        setCopyUi(true);
        const timer = window.setTimeout(() => {
          copyTimers.delete(copyBtn);
          setCopyUi(false);
        }, 1800);
        copyTimers.set(copyBtn, timer);
      });
    });
    hashRow.append(hashCode, copyBtn);
    item.append(metaRow, hashRow);
    macShaList.append(item);
  }
  macShaBlock.append(macShaTitle, macShaList);
  macDiscBody.append(macEnvCard, macTableWrap, macShaBlock);
  macDisclosure.append(macSummary, macDiscBody);

  macosView.append(macosNote, macosPanel, macDisclosure);

  container.append(head, reportBar, windowsView, macosView);
  section.append(container);

  renderMacMetric();

  const renderWindowsMetric = (): void => {
    const metric =
      WINDOWS_METRICS.find((m) => m.id === activeMetricId) ?? WINDOWS_METRICS[0];

    for (const [id, btn] of metricButtons.entries()) {
      const active = id === metric.id;
      btn.classList.toggle('is-active', active);
      btn.setAttribute('aria-pressed', active ? 'true' : 'false');
    }

    metricDesc.textContent = metric.description;

    const maxVal = Math.max(
      ...WINDOWS_BENCHMARKS.map((target) => metric.getBarValue(target)),
      0.0001,
    );

    for (const handle of rowHandles.values()) {
      const val = metric.getBarValue(handle.target);
      const pct = val <= 0 ? 0 : Math.max(2, Math.min(100, (val / maxVal) * 100));
      handle.fill.style.width = `${pct.toFixed(2)}%`;
      handle.primaryFig.textContent = metric.formatPrimary(handle.target);
      handle.secondaryFig.textContent = metric.formatSecondary(handle.target);
    }
  };

  const syncScopeState = (): void => {
    for (const [id, btn] of scopeButtons.entries()) {
      const active = id === activeScope;
      btn.classList.toggle('is-active', active);
      btn.setAttribute('aria-pressed', active ? 'true' : 'false');
    }
    windowsView.hidden = activeScope !== 'windows';
    macosView.hidden = activeScope !== 'macos';
  };

  renderWindowsMetric();
  syncScopeState();

  return {
    element: section,
    destroy(): void {
      for (const timer of copyTimers.values()) {
        window.clearTimeout(timer);
      }
      copyTimers.clear();
      for (const fn of cleanups) {
        fn();
      }
      cleanups.length = 0;
    },
  };
}
