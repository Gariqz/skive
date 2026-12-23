import { RELEASE_INFO } from '../data/releases';

function createIcon(kind: 'windows' | 'apple' | 'copy' | 'check'): SVGSVGElement {
  const ns = 'http://www.w3.org/2000/svg';
  const svg = document.createElementNS(ns, 'svg');
  svg.setAttribute('viewBox', '0 0 16 16');
  svg.setAttribute('width', kind === 'copy' || kind === 'check' ? '14' : '20');
  svg.setAttribute('height', kind === 'copy' || kind === 'check' ? '14' : '20');
  svg.setAttribute('fill', 'none');
  svg.setAttribute('stroke', 'currentColor');
  svg.setAttribute('stroke-width', '1.5');
  svg.setAttribute('stroke-linecap', 'round');
  svg.setAttribute('stroke-linejoin', 'round');
  svg.setAttribute('aria-hidden', 'true');

  if (kind === 'windows') {
    const p1 = document.createElementNS(ns, 'rect');
    p1.setAttribute('x', '2');
    p1.setAttribute('y', '2');
    p1.setAttribute('width', '5');
    p1.setAttribute('height', '5');
    p1.setAttribute('rx', '0.8');
    const p2 = document.createElementNS(ns, 'rect');
    p2.setAttribute('x', '9');
    p2.setAttribute('y', '2');
    p2.setAttribute('width', '5');
    p2.setAttribute('height', '5');
    p2.setAttribute('rx', '0.8');
    const p3 = document.createElementNS(ns, 'rect');
    p3.setAttribute('x', '2');
    p3.setAttribute('y', '9');
    p3.setAttribute('width', '5');
    p3.setAttribute('height', '5');
    p3.setAttribute('rx', '0.8');
    const p4 = document.createElementNS(ns, 'rect');
    p4.setAttribute('x', '9');
    p4.setAttribute('y', '9');
    p4.setAttribute('width', '5');
    p4.setAttribute('height', '5');
    p4.setAttribute('rx', '0.8');
    svg.append(p1, p2, p3, p4);
    return svg;
  }

  if (kind === 'apple') {
    const body = document.createElementNS(ns, 'path');
    body.setAttribute(
      'd',
      'M11.6 8.3C11.6 6.8 12.8 6 12.9 5.9C12.2 4.9 11.1 4.8 10.7 4.7C9.8 4.6 8.9 5.2 8.4 5.2C7.9 5.2 7.2 4.7 6.4 4.7C5.4 4.7 4.4 5.3 3.9 6.2C2.8 8.1 3.6 10.9 4.7 12.4C5.2 13.1 5.8 13.9 6.6 13.9C7.4 13.9 7.7 13.4 8.6 13.4C9.5 13.4 9.8 13.9 10.6 13.9C11.4 13.9 12 13.1 12.5 12.4C13.1 11.6 13.3 10.8 13.3 10.7C13.3 10.7 11.6 10 11.6 8.3Z',
    );
    const leaf = document.createElementNS(ns, 'path');
    leaf.setAttribute('d', 'M9.8 3.6C10.2 3.1 10.5 2.4 10.4 1.7C9.7 1.8 8.9 2.2 8.5 2.7C8.1 3.2 7.8 3.9 7.9 4.6C8.6 4.6 9.3 4.2 9.8 3.6Z');
    svg.append(body, leaf);
    return svg;
  }

  if (kind === 'check') {
    const path = document.createElementNS(ns, 'path');
    path.setAttribute('d', 'M3.2 8.4L6.4 11.6L12.8 4.8');
    svg.append(path);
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
    if (navigator.clipboard && navigator.clipboard.writeText) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
    // Fallback below
  }
  const area = document.createElement('textarea');
  area.value = text;
  area.setAttribute('readonly', '');
  area.style.position = 'fixed';
  area.style.opacity = '0';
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

export interface InstallersSectionHandle {
  element: HTMLElement;
  destroy: () => void;
}

export function createInstallersSection(onNavigate: (target: string) => void): InstallersSectionHandle {
  const timers = new Set<number>();

  const section = document.createElement('section');
  section.id = 'download';
  section.className = 'installers-section';
  section.setAttribute('aria-labelledby', 'download-heading');

  const container = document.createElement('div');
  container.className = 'container';

  const head = document.createElement('div');
  head.className = 'section-head';
  const headCopy = document.createElement('div');
  headCopy.className = 'section-head-copy';

  const h2 = document.createElement('h2');
  h2.id = 'download-heading';
  h2.className = 'section-title';
  h2.textContent = 'Install on Windows or macOS';

  const lead = document.createElement('p');
  lead.className = 'section-lead';
  lead.textContent =
    'Run the installer script or download a release archive directly. Verify checksums locally and inspect detected auth paths with skive-cli doctor.';

  headCopy.append(h2, lead);
  head.append(headCopy);

  const grid = document.createElement('div');
  grid.className = 'installers-grid';

  const makeCopyBtn = (command: string, label: string): HTMLButtonElement => {
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'pe-copy-btn';
    btn.setAttribute('aria-label', `Copy ${label}`);

    const setCopied = (copied: boolean): void => {
      btn.replaceChildren(
        createIcon(copied ? 'check' : 'copy'),
        Object.assign(document.createElement('span'), {
          textContent: copied ? 'Copied' : 'Copy',
        }),
      );
      btn.dataset.copied = copied ? 'true' : 'false';
    };

    setCopied(false);
    btn.addEventListener('click', () => {
      void copyString(command).then((ok) => {
        if (!ok) {
          return;
        }
        setCopied(true);
        const timer = window.setTimeout(() => {
          timers.delete(timer);
          setCopied(false);
        }, 1800);
        timers.add(timer);
      });
    });
    return btn;
  };

  const buildPlatformCard = (opts: {
    icon: 'windows' | 'apple';
    title: string;
    arch: string;
    desc: string;
    command: string;
    cmdLabel: string;
    primaryText: string;
    primaryUrl: string;
    secondaryText: string;
    secondaryUrl: string;
    secondaryInternal?: boolean;
  }): HTMLElement => {
    const card = document.createElement('article');
    card.className = 'glass-card installer-card';

    const cardHead = document.createElement('div');
    cardHead.className = 'installer-card-head';

    const plat = document.createElement('div');
    plat.className = 'installer-platform';
    const h3 = document.createElement('h3');
    h3.textContent = opts.title;
    plat.append(createIcon(opts.icon), h3);

    const arch = document.createElement('span');
    arch.className = 'installer-arch';
    arch.textContent = opts.arch;

    cardHead.append(plat, arch);

    const desc = document.createElement('p');
    desc.className = 'installer-desc';
    desc.textContent = opts.desc;

    const cmdBox = document.createElement('div');
    cmdBox.className = 'installer-cmd-box';
    const code = document.createElement('code');
    code.textContent = opts.command;
    cmdBox.append(code, makeCopyBtn(opts.command, opts.cmdLabel));

    const actions = document.createElement('div');
    actions.className = 'installer-actions';

    const primary = document.createElement('a');
    primary.className = 'btn-primary';
    primary.href = opts.primaryUrl;
    primary.target = '_blank';
    primary.rel = 'noopener noreferrer';
    primary.textContent = opts.primaryText;

    const secondary = document.createElement('a');
    secondary.className = 'btn-secondary';
    secondary.href = opts.secondaryUrl;
    secondary.textContent = opts.secondaryText;
    if (opts.secondaryInternal) {
      secondary.addEventListener('click', (ev) => {
        ev.preventDefault();
        onNavigate(opts.secondaryUrl);
      });
    } else {
      secondary.target = '_blank';
      secondary.rel = 'noopener noreferrer';
    }

    actions.append(primary, secondary);
    card.append(cardHead, desc, cmdBox, actions);
    return card;
  };

  grid.append(
    buildPlatformCard({
      icon: 'windows',
      title: 'Windows 10 / 11',
      arch: 'x64 · Zero-WARP Win32',
      desc: 'Installs skive.exe and skive-cli.exe to %LOCALAPPDATA%\\Skive\\bin, retires legacy Brim shortcuts cleanly while preserving user data, and seals tokens with DPAPI.',
      command: RELEASE_INFO.windowsPsCommand,
      cmdLabel: 'Windows PowerShell install command',
      primaryText: 'Download Setup (.exe)',
      primaryUrl: RELEASE_INFO.windowsSetupUrl,
      secondaryText: 'Portable Zip',
      secondaryUrl: RELEASE_INFO.windowsZipUrl,
    }),
    buildPlatformCard({
      icon: 'apple',
      title: 'macOS 13+',
      arch: 'Universal · arm64 + x86_64',
      desc: 'Builds or installs Skive.app with non-activating AppKit NSPanel, Login Keychain storage, and skive-cli on your PATH.',
      command: RELEASE_INFO.macosShCommand,
      cmdLabel: 'macOS install command',
      primaryText: 'Download Universal DMG',
      primaryUrl: RELEASE_INFO.macosDmgUrl,
      secondaryText: 'Quick Start Guide',
      secondaryUrl: '/docs/quick-start',
      secondaryInternal: true,
    }),
  );

  const verify = document.createElement('div');
  verify.className = 'installer-verify';
  const verifyCopy = document.createElement('p');
  verifyCopy.textContent = `Release ${RELEASE_INFO.version} ships signed checksums and headless CLI diagnostics.`;
  const verifyLinks = document.createElement('div');
  verifyLinks.className = 'installer-verify-links';

  const sums = document.createElement('a');
  sums.href = RELEASE_INFO.checksumsUrl;
  sums.target = '_blank';
  sums.rel = 'noopener noreferrer';
  sums.textContent = 'SHA256SUMS.txt';

  const releasePage = document.createElement('a');
  releasePage.href = RELEASE_INFO.releaseUrl;
  releasePage.target = '_blank';
  releasePage.rel = 'noopener noreferrer';
  releasePage.textContent = `GitHub ${RELEASE_INFO.version}`;

  const cliDoc = document.createElement('a');
  cliDoc.href = '/docs/cli';
  cliDoc.textContent = 'skive-cli reference';
  cliDoc.addEventListener('click', (ev) => {
    ev.preventDefault();
    onNavigate('/docs/cli');
  });

  verifyLinks.append(sums, releasePage, cliDoc);
  verify.append(verifyCopy, verifyLinks);

  container.append(head, grid, verify);
  section.append(container);

  return {
    element: section,
    destroy(): void {
      for (const t of timers) {
        window.clearTimeout(t);
      }
      timers.clear();
    },
  };
}
