import { mountSkiveStage3D, type SkiveStageController } from '../scene/skive-stage-3d';

function isMacClient(): boolean {
  if (typeof navigator === 'undefined') {
    return false;
  }
  return /Mac OS X|Macintosh/i.test(navigator.userAgent);
}

function createFactIcon(kind: 'layers' | 'cpu' | 'shield'): SVGSVGElement {
  const ns = 'http://www.w3.org/2000/svg';
  const svg = document.createElementNS(ns, 'svg');
  svg.setAttribute('viewBox', '0 0 16 16');
  svg.setAttribute('width', '16');
  svg.setAttribute('height', '16');
  svg.setAttribute('fill', 'none');
  svg.setAttribute('stroke', 'currentColor');
  svg.setAttribute('stroke-width', '1.5');
  svg.setAttribute('stroke-linecap', 'round');
  svg.setAttribute('stroke-linejoin', 'round');
  svg.setAttribute('aria-hidden', 'true');

  if (kind === 'layers') {
    const top = document.createElementNS(ns, 'path');
    top.setAttribute('d', 'M8 2.2L13.8 5.4L8 8.6L2.2 5.4L8 2.2Z');
    const mid = document.createElementNS(ns, 'path');
    mid.setAttribute('d', 'M2.2 8.4L8 11.6L13.8 8.4');
    const bot = document.createElementNS(ns, 'path');
    bot.setAttribute('d', 'M2.2 11.4L8 14.4L13.8 11.4');
    svg.append(top, mid, bot);
    return svg;
  }

  if (kind === 'cpu') {
    const box = document.createElementNS(ns, 'rect');
    box.setAttribute('x', '4');
    box.setAttribute('y', '4');
    box.setAttribute('width', '8');
    box.setAttribute('height', '8');
    box.setAttribute('rx', '1.5');
    const pins = document.createElementNS(ns, 'path');
    pins.setAttribute('d', 'M6.5 2V4M9.5 2V4M6.5 12V14M9.5 12V14M2 6.5H4M2 9.5H4M12 6.5H14M12 9.5H14');
    svg.append(box, pins);
    return svg;
  }

  const shield = document.createElementNS(ns, 'path');
  shield.setAttribute('d', 'M8 2L13 4V7.8C13 11 10.85 13.35 8 14.25C5.15 13.35 3 11 3 7.8V4L8 2Z');
  svg.append(shield);
  return svg;
}

export interface HeroSectionHandle {
  element: HTMLElement;
  stage: SkiveStageController;
  destroy: () => void;
}

export function createHeroSection(onNavigate: (target: string) => void): HeroSectionHandle {
  const section = document.createElement('section');
  section.className = 'hero-section';
  section.setAttribute('aria-labelledby', 'hero-heading');

  const container = document.createElement('div');
  container.className = 'container hero-grid';

  const copyCol = document.createElement('div');
  copyCol.className = 'hero-copy';

  const h1 = document.createElement('h1');
  h1.id = 'hero-heading';
  h1.className = 'hero-title';
  h1.textContent = 'Top-edge quota telemetry for coding agents';

  const lead = document.createElement('p');
  lead.className = 'hero-lead';
  lead.textContent =
    'Skive runs as a zero-WARP Win32 notch on Windows and a non-activating NSPanel on macOS. It tracks 15 providers, routes tasks with stdio MCP and preflight checks, and discovers Antigravity credentials across four local tiers.';

  const actions = document.createElement('div');
  actions.className = 'hero-actions';

  const primaryBtn = document.createElement('a');
  primaryBtn.className = 'btn-primary';
  primaryBtn.href = '/#download';
  primaryBtn.textContent = isMacClient() ? 'Download for macOS' : 'Download for Windows';

  const docsBtn = document.createElement('a');
  docsBtn.className = 'btn-secondary';
  docsBtn.href = '/docs';
  docsBtn.textContent = 'Read documentation';

  actions.append(primaryBtn, docsBtn);

  const facts = document.createElement('ul');
  facts.className = 'hero-facts';

  const factItems: ReadonlyArray<{ icon: 'layers' | 'cpu' | 'shield'; text: string }> = [
    { icon: 'layers', text: 'Zero-WARP Win32 and AppKit' },
    { icon: 'cpu', text: 'MCP server, advisor, and shell hooks' },
    { icon: 'shield', text: '4-tier local auth, zero telemetry' },
  ];

  for (const item of factItems) {
    const li = document.createElement('li');
    li.className = 'hero-fact';
    li.append(createFactIcon(item.icon), document.createTextNode(item.text));
    facts.append(li);
  }

  copyCol.append(h1, lead, actions, facts);

  const stageCol = document.createElement('div');
  stageCol.className = 'hero-stage-col';
  const stage = mountSkiveStage3D(stageCol);

  container.append(copyCol, stageCol);
  section.append(container);

  const onActionsClick = (ev: MouseEvent): void => {
    const anchor = (ev.target as HTMLElement | null)?.closest<HTMLAnchorElement>('a');
    if (!anchor) {
      return;
    }
    const href = anchor.getAttribute('href');
    if (href && !href.startsWith('http')) {
      ev.preventDefault();
      onNavigate(href);
    }
  };
  actions.addEventListener('click', onActionsClick);

  return {
    element: section,
    stage,
    destroy(): void {
      actions.removeEventListener('click', onActionsClick);
      stage.destroy();
    },
  };
}
