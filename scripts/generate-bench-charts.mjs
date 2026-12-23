#!/usr/bin/env node
/**
 * Zero-dependency data-driven SVG benchmark chart generator for Skive.
 *
 * Reads strictly from `benchmarks/results-windows-x64.json` and emits 4 crisp
 * 920 px GitHub-compatible Dark & Light SVG charts into `.github/readme/`:
 *   - bench-memory-dark.svg
 *   - bench-memory-light.svg
 *   - bench-footprint-dark.svg
 *   - bench-footprint-light.svg
 */

import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const ROOT_DIR = path.resolve(__dirname, '..');
const INPUT_PATH = path.join(ROOT_DIR, 'benchmarks', 'results-windows-x64.json');
const OUTPUT_DIR = path.join(ROOT_DIR, '.github', 'readme');

const SVG_WIDTH = 920;
const FRAME_INSET = 16;
const CONTENT_LEFT = 40;
const CONTENT_RIGHT = SVG_WIDTH - CONTENT_LEFT;
const FONT_SANS = "-apple-system, BlinkMacSystemFont, 'Segoe UI Variable', 'Segoe UI', system-ui, sans-serif";

const THEMES = {
  dark: {
    name: 'dark',
    canvasBg: '#090B0E',
    frameBg: '#0F1318',
    frameBorder: '#242C37',
    divider: '#1D242E',
    gridLine: '#1D242E',
    textPrimary: '#F4F7FA',
    textSecondary: '#A8B1BE',
    textMuted: '#7E8898',
    accent: '#22D3EE',
    accentText: '#22D3EE',
    accentMutedOpacity: 0.42,
    accentRowBg: '#22D3EE',
    accentRowBgOpacity: 0.06,
    accentRowBorder: '#22D3EE',
    accentRowBorderOpacity: 0.28,
    accentPillBg: '#22D3EE',
    accentPillBgOpacity: 0.10,
    accentPillBorder: '#22D3EE',
    accentPillBorderOpacity: 0.36,
    peer: '#586375',
    peerMutedOpacity: 0.44,
    pillBg: '#151A22',
    pillBorder: '#242C37',
  },
  light: {
    name: 'light',
    canvasBg: '#FFFFFF',
    frameBg: '#F4F7FA',
    frameBorder: '#D2DAE3',
    divider: '#E1E7EE',
    gridLine: '#E1E7EE',
    textPrimary: '#090B0E',
    textSecondary: '#4D5766',
    textMuted: '#636E7E',
    accent: '#0891B2',
    accentText: '#0E7490',
    accentMutedOpacity: 0.38,
    accentRowBg: '#0891B2',
    accentRowBgOpacity: 0.06,
    accentRowBorder: '#0891B2',
    accentRowBorderOpacity: 0.26,
    accentPillBg: '#0891B2',
    accentPillBgOpacity: 0.09,
    accentPillBorder: '#0891B2',
    accentPillBorderOpacity: 0.34,
    peer: '#94A3B8',
    peerMutedOpacity: 0.42,
    pillBg: '#FFFFFF',
    pillBorder: '#D2DAE3',
  },
};

function escapeXml(value) {
  return String(value)
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&apos;');
}

function requireFinite(value, label) {
  if (typeof value !== 'number' || !Number.isFinite(value)) {
    throw new Error(`Expected finite number for ${label}, got ${String(value)}`);
  }
  return value;
}

function round1(value) {
  return Math.round(value * 10) / 10;
}

function formatMb(value) {
  return (Math.round((value + 1e-9) * 100) / 100).toFixed(2);
}

function formatInt(value) {
  return Math.round(value).toLocaleString('en-US');
}

function formatCpu(value) {
  return `${value.toFixed(3)}%`;
}

function formatCountUnit(count, singular, plural) {
  const rounded = Math.round(count);
  return `${formatInt(rounded)} ${rounded === 1 ? singular : plural}`;
}

function pkgKindLabel(filename) {
  const lower = String(filename || '').toLowerCase();
  if (lower.endsWith('.zip')) return 'zip';
  if (lower.endsWith('.exe')) return 'exe';
  if (lower.endsWith('.msi')) return 'msi';
  return 'dl';
}

function cleanCpuName(cpu) {
  return String(cpu || '')
    .replace(/\s+\d+-Core\s+Processor$/i, '')
    .replace(/\s+Processor$/i, '')
    .trim();
}

function cleanOsName(os) {
  return String(os || '')
    .replace(/^Microsoft\s+/i, '')
    .trim();
}

/**
 * Conservative proportional character-width estimator for pill capsules so
 * labels never collide on Windows, macOS, or Linux fallback sans fonts.
 */
function estimateTextWidth(text, fontSize) {
  let units = 0;
  for (const ch of String(text)) {
    if (ch >= '0' && ch <= '9') {
      units += 0.58;
    } else if (' .,·:;|!'.includes(ch)) {
      units += 0.28;
    } else if ('ijltfrI'.includes(ch)) {
      units += 0.40;
    } else if ('mwMW'.includes(ch)) {
      units += 0.80;
    } else if (ch >= 'A' && ch <= 'Z') {
      units += 0.68;
    } else {
      units += 0.56;
    }
  }
  return units * fontSize * 1.08;
}

/**
 * Computes clean axis ticks and upper bound from observed data.
 */
function computeNiceAxis(maxValue, desiredSegments = 5) {
  const safeMax = Math.max(1, maxValue);
  const roughStep = safeMax / desiredSegments;
  const magnitude = 10 ** Math.floor(Math.log10(roughStep));
  const residual = roughStep / magnitude;

  let niceFactor = 10;
  if (residual <= 1) niceFactor = 1;
  else if (residual <= 2) niceFactor = 2;
  else if (residual <= 2.5) niceFactor = 2.5;
  else if (residual <= 5) niceFactor = 5;

  const step = niceFactor * magnitude;
  const axisMax = Math.ceil(safeMax / step) * step;
  const ticks = [];
  for (let v = 0; v <= axisMax + step * 0.001; v += step) {
    ticks.push(Math.round(v * 1000) / 1000);
  }
  return { axisMax, ticks };
}

function renderSvgShell({
  theme,
  height,
  titleId,
  descId,
  title,
  subtitle,
  ariaDesc,
  legendItems,
  body,
  footerText,
}) {
  const frameWidth = SVG_WIDTH - FRAME_INSET * 2;
  const frameHeight = height - FRAME_INSET * 2;

  // Render legend items right-aligned at y = 55 across from the title.
  let legendCursor = CONTENT_RIGHT;
  const legendEls = [];
  for (let i = legendItems.length - 1; i >= 0; i -= 1) {
    const item = legendItems[i];
    const labelW = Math.ceil(estimateTextWidth(item.label, 11));
    const swatchW = 10;
    const gapAfterSwatch = 6;
    const itemW = swatchW + gapAfterSwatch + labelW;
    const itemX = legendCursor - itemW;

    const fillOpacityAttr =
      item.opacity !== undefined ? ` fill-opacity="${item.opacity}"` : '';
    legendEls.push(
      `<rect x="${itemX}" y="46" width="${swatchW}" height="${swatchW}" rx="3" fill="${item.color}"${fillOpacityAttr}/>`,
      `<text x="${itemX + swatchW + gapAfterSwatch}" y="55" font-family="${FONT_SANS}" font-size="11" font-weight="500" fill="${theme.textSecondary}">${escapeXml(item.label)}</text>`
    );
    legendCursor = itemX - 16;
  }

  const footerY = height - FRAME_INSET - 16;
  const footerDividerY = footerY - 24;

  return [
    `<svg xmlns="http://www.w3.org/2000/svg" width="${SVG_WIDTH}" height="${height}" viewBox="0 0 ${SVG_WIDTH} ${height}" role="img" aria-labelledby="${titleId} ${descId}">`,
    `  <title id="${titleId}">${escapeXml(title)}</title>`,
    `  <desc id="${descId}">${escapeXml(ariaDesc)}</desc>`,
    `  <rect x="0" y="0" width="${SVG_WIDTH}" height="${height}" fill="${theme.canvasBg}"/>`,
    `  <rect x="${FRAME_INSET}" y="${FRAME_INSET}" width="${frameWidth}" height="${frameHeight}" rx="16" fill="${theme.frameBg}" stroke="${theme.frameBorder}" stroke-width="1"/>`,
    `  <text x="${CONTENT_LEFT}" y="56" font-family="${FONT_SANS}" font-size="18" font-weight="600" fill="${theme.textPrimary}">${escapeXml(title)}</text>`,
    `  <text x="${CONTENT_LEFT}" y="76" font-family="${FONT_SANS}" font-size="12" font-weight="400" fill="${theme.textSecondary}">${escapeXml(subtitle)}</text>`,
    ...legendEls.map((line) => `  ${line}`),
    `  <line x1="${CONTENT_LEFT}" y1="92" x2="${CONTENT_RIGHT}" y2="92" stroke="${theme.divider}" stroke-width="1"/>`,
    body,
    `  <line x1="${CONTENT_LEFT}" y1="${footerDividerY}" x2="${CONTENT_RIGHT}" y2="${footerDividerY}" stroke="${theme.divider}" stroke-width="1"/>`,
    `  <text x="${CONTENT_LEFT}" y="${footerY}" font-family="${FONT_SANS}" font-size="11" font-weight="400" fill="${theme.textMuted}" style="font-variant-numeric: tabular-nums;">${escapeXml(footerText)}</text>`,
    `</svg>`,
    '',
  ].join('\n');
}

function buildFooterText(data) {
  const env = data.environment || {};
  const meth = data.methodology || {};
  const cpu = cleanCpuName(env.cpu);
  const os = cleanOsName(env.os);
  const runs = requireFinite(meth.runs_per_target, 'methodology.runs_per_target');
  const windowSec = requireFinite(meth.sample_window_seconds, 'methodology.sample_window_seconds');
  const intervalMs = requireFinite(meth.sample_interval_ms, 'methodology.sample_interval_ms');
  const scope = meth.accounting_scope
    ? 'Full recursive Win32 process tree'
    : 'Process tree';
  return `${cpu} · ${os} · ${runs}×${windowSec}s median (${intervalMs} ms interval) · ${scope}`;
}

function buildMemoryRows(data) {
  if (!Array.isArray(data.targets) || data.targets.length === 0) {
    throw new Error('benchmarks/results-windows-x64.json must contain a non-empty targets array');
  }

  return data.targets
    .map((t) => {
      const s = t.summary || {};
      return {
        slug: String(t.slug || ''),
        name: String(t.name || ''),
        version: String(t.version || ''),
        stack: String(t.stack || ''),
        highlight: Boolean(t.highlight),
        privWs: requireFinite(s.priv_ws_mb?.median, `${t.slug}.summary.priv_ws_mb.median`),
        privWsP95: requireFinite(s.priv_ws_mb?.p95, `${t.slug}.summary.priv_ws_mb.p95`),
        privCommit: requireFinite(s.priv_commit_mb?.median, `${t.slug}.summary.priv_commit_mb.median`),
        procs: requireFinite(s.processes?.median, `${t.slug}.summary.processes.median`),
        idleCpuPct: requireFinite(s.idle_cpu_pct?.median, `${t.slug}.summary.idle_cpu_pct.median`),
      };
    })
    .sort((a, b) => a.privWs - b.privWs || a.privCommit - b.privCommit);
}

/**
 * Deduplicates shared installer/archive artifacts (e.g., collapsed vs expanded
 * modes of the same executable) using `artifact.sha256` and `repo`, keeping
 * the first measured baseline while deriving the shared product name cleanly.
 */
function buildFootprintRows(data) {
  if (!Array.isArray(data.targets) || data.targets.length === 0) {
    throw new Error('benchmarks/results-windows-x64.json must contain a non-empty targets array');
  }

  const groups = new Map();
  for (const t of data.targets) {
    const key = `${t.repo || t.slug}::${t.artifact?.sha256 || t.slug}`;
    if (!groups.has(key)) {
      groups.set(key, []);
    }
    groups.get(key).push(t);
  }

  const rows = [];
  for (const entries of groups.values()) {
    const primary = entries[0];
    let displayName = String(primary.name || '');
    if (entries.length > 1) {
      const bases = entries.map((e) => String(e.name || '').replace(/\s*\([^)]*\)\s*$/, '').trim());
      if (bases.every((b) => b && b === bases[0])) {
        displayName = bases[0];
      }
    }

    const art = primary.artifact || {};
    const s = primary.summary || {};
    rows.push({
      slug: String(primary.slug || ''),
      name: displayName,
      version: String(primary.version || ''),
      stack: String(primary.stack || ''),
      highlight: entries.some((e) => Boolean(e.highlight)),
      pkgKind: pkgKindLabel(art.filename),
      downloadMb: requireFinite(art.download_mb, `${primary.slug}.artifact.download_mb`),
      installedMb: requireFinite(art.installed_mb, `${primary.slug}.artifact.installed_mb`),
      fileCount: requireFinite(art.file_count, `${primary.slug}.artifact.file_count`),
      procs: requireFinite(s.processes?.median, `${primary.slug}.summary.processes.median`),
      threads: requireFinite(s.threads?.median, `${primary.slug}.summary.threads.median`),
      handles: requireFinite(s.handles?.median, `${primary.slug}.summary.handles.median`),
    });
  }

  return rows.sort((a, b) => a.installedMb - b.installedMb || a.downloadMb - b.downloadMb);
}

function renderMemoryChart(data, theme) {
  const rows = buildMemoryRows(data);
  const maxMem = Math.max(...rows.map((r) => Math.max(r.privWs, r.privCommit)));
  const { axisMax, ticks } = computeNiceAxis(maxMem, 5);

  const labelX = 48;
  const barX = 320;
  const barWidth = 304;
  const metaRightX = 872;

  const headerBaselineY = 112;
  const rowsStartY = 124;
  const rowHeight = 52;
  const rowGap = 4;
  const rowPitch = rowHeight + rowGap;
  const rowsBottomY = rowsStartY + rows.length * rowPitch - rowGap;
  const axisTickY = rowsBottomY + 20;
  const totalHeight = axisTickY + 72;

  const lines = [];

  // Column headers
  lines.push(
    `  <text x="${labelX}" y="${headerBaselineY}" font-family="${FONT_SANS}" font-size="11" font-weight="500" fill="${theme.textMuted}">Application</text>`,
    `  <text x="${barX}" y="${headerBaselineY}" font-family="${FONT_SANS}" font-size="11" font-weight="500" fill="${theme.textMuted}">Private WS &amp; Private Commit (MB)</text>`,
    `  <text x="${metaRightX}" y="${headerBaselineY}" text-anchor="end" font-family="${FONT_SANS}" font-size="11" font-weight="500" fill="${theme.textMuted}">Median WS / Commit · P95 / Procs / Idle CPU</text>`
  );

  // Vertical gridlines behind rows
  for (const tick of ticks) {
    const x = round1(barX + (tick / axisMax) * barWidth);
    lines.push(
      `  <line x1="${x}" y1="${rowsStartY - 4}" x2="${x}" y2="${rowsBottomY + 4}" stroke="${theme.gridLine}" stroke-width="1"/>`
    );
  }

  // Rows
  rows.forEach((row, index) => {
    const rowY = rowsStartY + index * rowPitch;
    const prevHighlighted = index > 0 && rows[index - 1].highlight;

    if (row.highlight) {
      lines.push(
        `  <rect x="32" y="${rowY}" width="856" height="${rowHeight}" rx="10" fill="${theme.accentRowBg}" fill-opacity="${theme.accentRowBgOpacity}" stroke="${theme.accentRowBorder}" stroke-opacity="${theme.accentRowBorderOpacity}" stroke-width="1"/>`
      );
    } else if (index > 0 && !prevHighlighted) {
      lines.push(
        `  <line x1="${labelX}" y1="${rowY - 2}" x2="${metaRightX}" y2="${rowY - 2}" stroke="${theme.divider}" stroke-width="1"/>`
      );
    }

    const barColor = row.highlight ? theme.accent : theme.peer;
    const commitOpacity = row.highlight ? theme.accentMutedOpacity : theme.peerMutedOpacity;
    const wsBarW = row.privWs > 0 ? Math.max(3, round1((row.privWs / axisMax) * barWidth)) : 0;
    const commitBarW = row.privCommit > 0 ? Math.max(3, round1((row.privCommit / axisMax) * barWidth)) : 0;

    const nameWeight = row.highlight ? '600' : '500';
    const wsTextColor = row.highlight ? theme.accentText : theme.textPrimary;

    lines.push(
      `  <text x="${labelX}" y="${rowY + 21}" font-family="${FONT_SANS}" font-size="13" font-weight="${nameWeight}" fill="${theme.textPrimary}">${escapeXml(row.name)}<tspan dx="6" font-size="11" font-weight="400" fill="${theme.textMuted}">${escapeXml(row.version)}</tspan></text>`,
      `  <text x="${labelX}" y="${rowY + 39}" font-family="${FONT_SANS}" font-size="11" font-weight="400" fill="${theme.textSecondary}">${escapeXml(row.stack)}</text>`,
      `  <rect x="${barX}" y="${rowY + 13}" width="${wsBarW}" height="10" rx="3" fill="${barColor}"/>`,
      `  <rect x="${barX}" y="${rowY + 27}" width="${commitBarW}" height="6" rx="3" fill="${barColor}" fill-opacity="${commitOpacity}"/>`,
      `  <text x="${metaRightX}" y="${rowY + 21}" text-anchor="end" font-family="${FONT_SANS}" font-size="12" style="font-variant-numeric: tabular-nums;">` +
        `<tspan font-weight="600" fill="${wsTextColor}">${formatMb(row.privWs)} MB</tspan>` +
        `<tspan font-weight="400" fill="${theme.textMuted}"> WS</tspan>` +
        `<tspan font-weight="400" fill="${theme.textMuted}"> · </tspan>` +
        `<tspan font-weight="500" fill="${theme.textSecondary}">${formatMb(row.privCommit)} MB</tspan>` +
        `<tspan font-weight="400" fill="${theme.textMuted}"> commit</tspan>` +
      `</text>`,
      `  <text x="${metaRightX}" y="${rowY + 39}" text-anchor="end" font-family="${FONT_SANS}" font-size="10.5" font-weight="400" fill="${theme.textMuted}" style="font-variant-numeric: tabular-nums;">P95 ${formatMb(row.privWsP95)} MB · ${escapeXml(formatCountUnit(row.procs, 'proc', 'procs'))} · ${escapeXml(formatCpu(row.idleCpuPct))} CPU</text>`
    );
  });

  // Axis tick labels centered directly on each gridline
  ticks.forEach((tick, idx) => {
    const x = round1(barX + (tick / axisMax) * barWidth);
    const label = idx === ticks.length - 1 ? `${tick} MB` : `${tick}`;
    lines.push(
      `  <text x="${x}" y="${axisTickY}" text-anchor="middle" font-family="${FONT_SANS}" font-size="11" font-weight="400" fill="${theme.textMuted}" style="font-variant-numeric: tabular-nums;">${label}</text>`
    );
  });

  return renderSvgShell({
    theme,
    height: totalHeight,
    titleId: `skive-bench-memory-${theme.name}-title`,
    descId: `skive-bench-memory-${theme.name}-desc`,
    title: 'Cold-idle RAM footprint (Windows x64)',
    subtitle: 'Median Private Working Set vs. Private Commit across 3 × 60s unauthenticated idle runs',
    ariaDesc: 'Horizontal comparison chart of Private Working Set and Private Commit memory in megabytes across measured Windows quota monitors.',
    legendItems: [
      { label: 'Skive WS', color: theme.accent },
      { label: 'Peer WS', color: theme.peer },
      { label: 'Private Commit', color: theme.peer, opacity: theme.peerMutedOpacity },
    ],
    body: lines.join('\n'),
    footerText: buildFooterText(data),
  });
}

function renderFootprintChart(data, theme) {
  const rows = buildFootprintRows(data);
  const maxDisk = Math.max(...rows.map((r) => Math.max(r.installedMb, r.downloadMb)));
  const { axisMax, ticks } = computeNiceAxis(maxDisk, 4);

  const labelX = 48;
  const barX = 312;
  const barWidth = 260;
  const metaRightX = 872;

  const headerBaselineY = 112;
  const rowsStartY = 124;
  const rowHeight = 56;
  const rowGap = 4;
  const rowPitch = rowHeight + rowGap;
  const rowsBottomY = rowsStartY + rows.length * rowPitch - rowGap;
  const axisTickY = rowsBottomY + 20;
  const totalHeight = axisTickY + 72;

  const lines = [];

  // Column headers
  lines.push(
    `  <text x="${labelX}" y="${headerBaselineY}" font-family="${FONT_SANS}" font-size="11" font-weight="500" fill="${theme.textMuted}">Application</text>`,
    `  <text x="${barX}" y="${headerBaselineY}" font-family="${FONT_SANS}" font-size="11" font-weight="500" fill="${theme.textMuted}">On-Disk &amp; Download (MB)</text>`,
    `  <text x="${metaRightX}" y="${headerBaselineY}" text-anchor="end" font-family="${FONT_SANS}" font-size="11" font-weight="500" fill="${theme.textMuted}">Disk / Download · Process Tree</text>`
  );

  // Vertical gridlines behind rows
  for (const tick of ticks) {
    const x = round1(barX + (tick / axisMax) * barWidth);
    lines.push(
      `  <line x1="${x}" y1="${rowsStartY - 4}" x2="${x}" y2="${rowsBottomY + 4}" stroke="${theme.gridLine}" stroke-width="1"/>`
    );
  }

  // Rows
  rows.forEach((row, index) => {
    const rowY = rowsStartY + index * rowPitch;
    const prevHighlighted = index > 0 && rows[index - 1].highlight;

    if (row.highlight) {
      lines.push(
        `  <rect x="32" y="${rowY}" width="856" height="${rowHeight}" rx="10" fill="${theme.accentRowBg}" fill-opacity="${theme.accentRowBgOpacity}" stroke="${theme.accentRowBorder}" stroke-opacity="${theme.accentRowBorderOpacity}" stroke-width="1"/>`
      );
    } else if (index > 0 && !prevHighlighted) {
      lines.push(
        `  <line x1="${labelX}" y1="${rowY - 2}" x2="${metaRightX}" y2="${rowY - 2}" stroke="${theme.divider}" stroke-width="1"/>`
      );
    }

    const barColor = row.highlight ? theme.accent : theme.peer;
    const downloadOpacity = row.highlight ? theme.accentMutedOpacity : theme.peerMutedOpacity;
    const diskBarW = row.installedMb > 0 ? Math.max(3, round1((row.installedMb / axisMax) * barWidth)) : 0;
    const dlBarW = row.downloadMb > 0 ? Math.max(3, round1((row.downloadMb / axisMax) * barWidth)) : 0;

    const nameWeight = row.highlight ? '600' : '500';
    const diskTextColor = row.highlight ? theme.accentText : theme.textPrimary;

    lines.push(
      `  <text x="${labelX}" y="${rowY + 21}" font-family="${FONT_SANS}" font-size="13" font-weight="${nameWeight}" fill="${theme.textPrimary}">${escapeXml(row.name)}<tspan dx="6" font-size="11" font-weight="400" fill="${theme.textMuted}">${escapeXml(row.version)}</tspan></text>`,
      `  <text x="${labelX}" y="${rowY + 40}" font-family="${FONT_SANS}" font-size="11" font-weight="400" fill="${theme.textSecondary}">${escapeXml(row.stack)}</text>`,
      `  <rect x="${barX}" y="${rowY + 13}" width="${diskBarW}" height="10" rx="3" fill="${barColor}"/>`,
      `  <rect x="${barX}" y="${rowY + 27}" width="${dlBarW}" height="6" rx="3" fill="${barColor}" fill-opacity="${downloadOpacity}"/>`,
      `  <text x="${metaRightX}" y="${rowY + 21}" text-anchor="end" font-family="${FONT_SANS}" font-size="12" style="font-variant-numeric: tabular-nums;">` +
        `<tspan font-weight="600" fill="${diskTextColor}">${formatMb(row.installedMb)} MB</tspan>` +
        `<tspan font-weight="400" fill="${theme.textMuted}"> disk · </tspan>` +
        `<tspan font-weight="500" fill="${theme.textSecondary}">${formatMb(row.downloadMb)} MB</tspan>` +
        `<tspan font-weight="400" fill="${theme.textMuted}"> ${escapeXml(row.pkgKind)} (${escapeXml(formatCountUnit(row.fileCount, 'file', 'files'))})</tspan>` +
      `</text>`
    );

    // Process / Thread / Handle summary pills laid out right-to-left
    const pillLabels = [
      formatCountUnit(row.procs, 'proc', 'procs'),
      formatCountUnit(row.threads, 'thread', 'threads'),
      formatCountUnit(row.handles, 'handle', 'handles'),
    ];
    const pillHeight = 20;
    const pillY = rowY + 28;
    const pillFill = row.highlight ? theme.accentPillBg : theme.pillBg;
    const pillFillOpacityAttr = row.highlight
      ? ` fill-opacity="${theme.accentPillBgOpacity}"`
      : '';
    const pillStroke = row.highlight ? theme.accentPillBorder : theme.pillBorder;
    const pillStrokeOpacityAttr = row.highlight
      ? ` stroke-opacity="${theme.accentPillBorderOpacity}"`
      : '';
    const pillTextColor = row.highlight ? theme.accentText : theme.textSecondary;

    let pillRightCursor = metaRightX;
    const pillEls = [];
    for (let i = pillLabels.length - 1; i >= 0; i -= 1) {
      const label = pillLabels[i];
      const estW = estimateTextWidth(label, 10.5);
      const pillW = Math.ceil((estW + 16) / 2) * 2;
      const pillX = pillRightCursor - pillW;
      const pillMidX = round1(pillX + pillW / 2);

      pillEls.unshift(
        `  <rect x="${pillX}" y="${pillY}" width="${pillW}" height="${pillHeight}" rx="10" fill="${pillFill}"${pillFillOpacityAttr} stroke="${pillStroke}"${pillStrokeOpacityAttr} stroke-width="1"/>`,
        `  <text x="${pillMidX}" y="${pillY + 13.5}" text-anchor="middle" font-family="${FONT_SANS}" font-size="10.5" font-weight="500" fill="${pillTextColor}" style="font-variant-numeric: tabular-nums;">${escapeXml(label)}</text>`
      );
      pillRightCursor = pillX - 6;
    }
    lines.push(...pillEls);
  });

  // Axis tick labels centered directly on each gridline
  ticks.forEach((tick, idx) => {
    const x = round1(barX + (tick / axisMax) * barWidth);
    const label = idx === ticks.length - 1 ? `${tick} MB` : `${tick}`;
    lines.push(
      `  <text x="${x}" y="${axisTickY}" text-anchor="middle" font-family="${FONT_SANS}" font-size="11" font-weight="400" fill="${theme.textMuted}" style="font-variant-numeric: tabular-nums;">${label}</text>`
    );
  });

  return renderSvgShell({
    theme,
    height: totalHeight,
    titleId: `skive-bench-footprint-${theme.name}-title`,
    descId: `skive-bench-footprint-${theme.name}-desc`,
    title: 'Package, disk, and process footprint (Windows x64)',
    subtitle: 'Extracted on-disk size vs. release download alongside idle process, thread, and handle counts',
    ariaDesc: 'Horizontal comparison chart of installed on-disk size, download size, and Win32 process tree resource counts across measured Windows quota monitors.',
    legendItems: [
      { label: 'Skive disk', color: theme.accent },
      { label: 'Peer disk', color: theme.peer },
      { label: 'Download size', color: theme.peer, opacity: theme.peerMutedOpacity },
    ],
    body: lines.join('\n'),
    footerText: buildFooterText(data),
  });
}

function main() {
  const rawJson = readFileSync(INPUT_PATH, 'utf8');
  const data = JSON.parse(rawJson);

  mkdirSync(OUTPUT_DIR, { recursive: true });

  const outputs = [
    ['bench-memory-dark.svg', renderMemoryChart(data, THEMES.dark)],
    ['bench-memory-light.svg', renderMemoryChart(data, THEMES.light)],
    ['bench-footprint-dark.svg', renderFootprintChart(data, THEMES.dark)],
    ['bench-footprint-light.svg', renderFootprintChart(data, THEMES.light)],
  ];

  for (const [filename, svg] of outputs) {
    const outPath = path.join(OUTPUT_DIR, filename);
    writeFileSync(outPath, svg, 'utf8');
    console.log(`${filename}: ${Buffer.byteLength(svg, 'utf8')} bytes`);
  }
}

main();
