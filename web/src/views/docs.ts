import {
  DOCS_CHAPTERS,
  getChapterSearchText,
  getDocsChapter,
  type DocsBlock,
  type DocsChapter,
  type DocsSlug,
} from '../data/docs';
import { PROVIDERS } from '../data/providers';

type OsTarget = 'windows' | 'macos';
type SvgKind = 'search' | 'copy' | 'check' | 'chevron' | 'menu' | 'info' | 'shield' | 'warning';

const CHAPTER_SEARCH_INDEX = new Map<DocsSlug, string>(
  DOCS_CHAPTERS.map((chapter) => [chapter.slug, getChapterSearchText(chapter)]),
);

function detectDefaultOs(): OsTarget {
  if (typeof navigator === 'undefined') {
    return 'windows';
  }
  return /Mac OS X|Macintosh/i.test(navigator.userAgent) ? 'macos' : 'windows';
}

function prefersReducedMotion(): boolean {
  if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') {
    return false;
  }
  return window.matchMedia('(prefers-reduced-motion: reduce)').matches;
}

function createSvgIcon(kind: SvgKind): SVGSVGElement {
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

  if (kind === 'search') {
    const circle = document.createElementNS(ns, 'circle');
    circle.setAttribute('cx', '7');
    circle.setAttribute('cy', '7');
    circle.setAttribute('r', '4.75');
    const line = document.createElementNS(ns, 'path');
    line.setAttribute('d', 'M10.6 10.6L14 14');
    svg.append(circle, line);
    return svg;
  }

  if (kind === 'check') {
    const path = document.createElementNS(ns, 'path');
    path.setAttribute('d', 'M3.2 8.4L6.4 11.6L12.8 4.8');
    svg.append(path);
    return svg;
  }

  if (kind === 'chevron') {
    const path = document.createElementNS(ns, 'path');
    path.setAttribute('d', 'M4.5 6L8 9.5L11.5 6');
    svg.append(path);
    return svg;
  }

  if (kind === 'menu') {
    const path = document.createElementNS(ns, 'path');
    path.setAttribute('d', 'M2.5 4.25H13.5M2.5 8H13.5M2.5 11.75H13.5');
    svg.append(path);
    return svg;
  }

  if (kind === 'info') {
    const circle = document.createElementNS(ns, 'circle');
    circle.setAttribute('cx', '8');
    circle.setAttribute('cy', '8');
    circle.setAttribute('r', '6');
    const stem = document.createElementNS(ns, 'path');
    stem.setAttribute('d', 'M8 7.25V11.25M8 4.75H8.01');
    svg.append(circle, stem);
    return svg;
  }

  if (kind === 'shield') {
    const shield = document.createElementNS(ns, 'path');
    shield.setAttribute('d', 'M8 2L13 4V7.8C13 11 10.85 13.35 8 14.25C5.15 13.35 3 11 3 7.8V4L8 2Z');
    svg.append(shield);
    return svg;
  }

  if (kind === 'warning') {
    const tri = document.createElementNS(ns, 'path');
    tri.setAttribute('d', 'M8 2.4L14 13.2H2L8 2.4Z');
    const line = document.createElementNS(ns, 'path');
    line.setAttribute('d', 'M8 6.4V9.4M8 11.2H8.01');
    svg.append(tri, line);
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

async function copyText(value: string): Promise<boolean> {
  try {
    if (typeof navigator !== 'undefined' && navigator.clipboard && navigator.clipboard.writeText) {
      await navigator.clipboard.writeText(value);
      return true;
    }
  } catch {
    // Fall back to execCommand when clipboard permission is unavailable.
  }

  if (typeof document === 'undefined') {
    return false;
  }

  const area = document.createElement('textarea');
  area.value = value;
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

function appendHighlightedText(target: HTMLElement, text: string, query: string): void {
  target.replaceChildren();
  if (!query) {
    target.textContent = text;
    return;
  }

  const lower = text.toLowerCase();
  const qLen = query.length;
  let cursor = 0;

  while (cursor < text.length) {
    const idx = lower.indexOf(query, cursor);
    if (idx === -1) {
      target.append(document.createTextNode(text.slice(cursor)));
      break;
    }
    if (idx > cursor) {
      target.append(document.createTextNode(text.slice(cursor, idx)));
    }
    const mark = document.createElement('mark');
    mark.textContent = text.slice(idx, idx + qLen);
    target.append(mark);
    cursor = idx + qLen;
  }
}

function findMatchingSectionTitle(chapter: DocsChapter, query: string): string | null {
  for (const section of chapter.sections) {
    if (section.title.toLowerCase().includes(query)) {
      return section.title;
    }
  }
  return null;
}

function isEditableElement(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) {
    return false;
  }
  const tag = target.tagName;
  return tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || target.isContentEditable;
}

export function mountDocsView(
  container: HTMLElement,
  initialSlug?: string,
  onNavigateSlug?: (slug: string) => void,
): () => void {
  let activeSlug: DocsSlug = getDocsChapter(initialSlug).slug;
  let searchQuery = '';
  let mobileMenuOpen = false;
  let osPreference: OsTarget = detectDefaultOs();

  const cleanups: Array<() => void> = [];
  const copyTimers = new Map<HTMLButtonElement, number>();
  let tocObserver: IntersectionObserver | null = null;

  const clearCopyTimers = (): void => {
    for (const timer of copyTimers.values()) {
      window.clearTimeout(timer);
    }
    copyTimers.clear();
  };

  const makeCopyButton = (getValue: () => string, labelName: string): HTMLButtonElement => {
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'pe-copy-btn';
    btn.setAttribute('aria-label', `Copy ${labelName}`);

    const setLabel = (copied: boolean): void => {
      btn.replaceChildren();
      const icon = createSvgIcon(copied ? 'check' : 'copy');
      const text = document.createElement('span');
      text.textContent = copied ? 'Copied' : 'Copy';
      btn.append(icon, text);
      btn.dataset.copied = copied ? 'true' : 'false';
    };

    setLabel(false);

    btn.addEventListener('click', () => {
      void copyText(getValue()).then((ok) => {
        if (!ok) {
          return;
        }
        const prev = copyTimers.get(btn);
        if (prev !== undefined) {
          window.clearTimeout(prev);
        }
        setLabel(true);
        const next = window.setTimeout(() => {
          copyTimers.delete(btn);
          setLabel(false);
        }, 1800);
        copyTimers.set(btn, next);
      });
    });

    return btn;
  };

  const shell = document.createElement('div');
  shell.className = 'docs-shell';

  const mobileToggle = document.createElement('button');
  mobileToggle.type = 'button';
  mobileToggle.className = 'docs-mobile-nav-toggle';
  mobileToggle.setAttribute('aria-expanded', 'false');
  mobileToggle.setAttribute('aria-controls', 'skive-docs-sidebar');
  const toggleText = document.createElement('span');
  toggleText.textContent = 'Documentation chapters';
  mobileToggle.append(createSvgIcon('menu'), toggleText);

  const sidebar = document.createElement('aside');
  sidebar.id = 'skive-docs-sidebar';
  sidebar.className = 'docs-sidebar';
  sidebar.setAttribute('aria-label', 'Documentation navigation');

  const searchWrap = document.createElement('div');
  searchWrap.className = 'docs-search-wrap';
  const searchInput = document.createElement('input');
  searchInput.type = 'search';
  searchInput.className = 'docs-search';
  searchInput.placeholder = 'Search docs (press /)';
  searchInput.setAttribute('aria-label', 'Search documentation');
  const shortcutKey = document.createElement('kbd');
  shortcutKey.textContent = '/';
  shortcutKey.setAttribute('aria-hidden', 'true');
  searchWrap.append(createSvgIcon('search'), searchInput, shortcutKey);

  const nav = document.createElement('nav');
  nav.className = 'docs-nav';
  nav.setAttribute('aria-label', 'Documentation chapters');

  const navEmpty = document.createElement('div');
  navEmpty.className = 'pe-empty';
  navEmpty.hidden = true;
  const navEmptyMsg = document.createElement('p');
  const navEmptyBtn = document.createElement('button');
  navEmptyBtn.type = 'button';
  navEmptyBtn.className = 'pill-btn';
  navEmptyBtn.textContent = 'Clear search';
  navEmpty.append(navEmptyMsg, navEmptyBtn);

  sidebar.append(searchWrap, nav, navEmpty);

  const main = document.createElement('main');
  main.className = 'docs-main';

  const article = document.createElement('article');
  article.className = 'docs-article';
  main.append(article);

  const toc = document.createElement('aside');
  toc.className = 'docs-toc';
  toc.setAttribute('aria-label', 'On this page');

  shell.append(mobileToggle, sidebar, main, toc);

  const setMobileOpen = (open: boolean): void => {
    mobileMenuOpen = open;
    sidebar.classList.toggle('is-open', open);
    mobileToggle.setAttribute('aria-expanded', open ? 'true' : 'false');
  };

  const onMobileToggleClick = (): void => {
    setMobileOpen(!mobileMenuOpen);
  };
  mobileToggle.addEventListener('click', onMobileToggleClick);
  cleanups.push(() => mobileToggle.removeEventListener('click', onMobileToggleClick));

  const navButtons = new Map<
    DocsSlug,
    { btn: HTMLButtonElement; titleEl: HTMLSpanElement; hintEl: HTMLSpanElement }
  >();

  for (const chapter of DOCS_CHAPTERS) {
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'docs-nav-btn';

    const titleEl = document.createElement('span');
    titleEl.textContent = chapter.title;
    const hintEl = document.createElement('span');
    hintEl.className = 'docs-nav-hint';
    hintEl.hidden = true;

    btn.append(titleEl, hintEl);

    const onClick = (): void => {
      navigateToChapter(chapter.slug);
    };
    btn.addEventListener('click', onClick);
    cleanups.push(() => btn.removeEventListener('click', onClick));

    navButtons.set(chapter.slug, { btn, titleEl, hintEl });
    nav.append(btn);
  }

  const updateNavFilter = (): DocsChapter[] => {
    const q = searchQuery;
    const matchedChapters: DocsChapter[] = [];

    for (const chapter of DOCS_CHAPTERS) {
      const entry = navButtons.get(chapter.slug);
      if (!entry) {
        continue;
      }
      const { btn, titleEl, hintEl } = entry;
      const corpus = CHAPTER_SEARCH_INDEX.get(chapter.slug) ?? '';
      const isMatch = q.length === 0 || corpus.includes(q);
      const isActive = chapter.slug === activeSlug;

      btn.hidden = !isMatch;
      btn.classList.toggle('is-active', isActive);
      btn.classList.toggle('is-match', q.length > 0 && isMatch);
      if (isActive) {
        btn.setAttribute('aria-current', 'page');
      } else {
        btn.removeAttribute('aria-current');
      }

      appendHighlightedText(titleEl, chapter.title, q);

      if (q.length > 0 && isMatch) {
        matchedChapters.push(chapter);
        const sectionHit = findMatchingSectionTitle(chapter, q);
        hintEl.textContent = sectionHit ? `Section: ${sectionHit}` : 'Match in chapter';
        hintEl.hidden = false;
      } else {
        hintEl.hidden = true;
        hintEl.textContent = '';
      }
    }

    if (q.length > 0 && matchedChapters.length === 0) {
      navEmptyMsg.textContent = `No chapters match "${searchInput.value.trim()}".`;
      navEmpty.hidden = false;
    } else {
      navEmpty.hidden = true;
    }

    return matchedChapters;
  };

  const navigateToChapter = (slug: DocsSlug): void => {
    const changed = activeSlug !== slug;
    activeSlug = slug;
    setMobileOpen(false);
    updateNavFilter();
    if (changed) {
      renderActiveChapter();
      onNavigateSlug?.(slug);
      main.scrollIntoView({ behavior: prefersReducedMotion() ? 'auto' : 'smooth', block: 'start' });
    }
  };

  const clearSearch = (): void => {
    searchQuery = '';
    searchInput.value = '';
    updateNavFilter();
  };

  navEmptyBtn.addEventListener('click', clearSearch);
  cleanups.push(() => navEmptyBtn.removeEventListener('click', clearSearch));

  const onSearchInput = (): void => {
    searchQuery = searchInput.value.trim().toLowerCase();
    updateNavFilter();
  };
  searchInput.addEventListener('input', onSearchInput);
  cleanups.push(() => searchInput.removeEventListener('input', onSearchInput));

  const onSearchKeydown = (ev: KeyboardEvent): void => {
    if (ev.key === 'Escape') {
      if (searchInput.value) {
        ev.preventDefault();
        clearSearch();
      } else {
        searchInput.blur();
      }
      return;
    }
    if (ev.key === 'Enter' && searchQuery) {
      const matches = updateNavFilter();
      if (matches.length > 0 && !matches.some((c) => c.slug === activeSlug)) {
        ev.preventDefault();
        navigateToChapter(matches[0].slug);
      }
    }
  };
  searchInput.addEventListener('keydown', onSearchKeydown);
  cleanups.push(() => searchInput.removeEventListener('keydown', onSearchKeydown));

  const onGlobalKeydown = (ev: KeyboardEvent): void => {
    if (ev.key === '/' && !ev.metaKey && !ev.ctrlKey && !ev.altKey && !isEditableElement(ev.target)) {
      ev.preventDefault();
      if (!mobileMenuOpen && window.matchMedia('(max-width: 960px)').matches) {
        setMobileOpen(true);
      }
      searchInput.focus();
      searchInput.select();
    }
  };
  window.addEventListener('keydown', onGlobalKeydown);
  cleanups.push(() => window.removeEventListener('keydown', onGlobalKeydown));

  const renderBlock = (block: DocsBlock): HTMLElement => {
    if (block.type === 'paragraph') {
      const p = document.createElement('p');
      p.textContent = block.text;
      return p;
    }

    if (block.type === 'list') {
      const list = document.createElement(block.ordered ? 'ol' : 'ul');
      for (const item of block.items) {
        const li = document.createElement('li');
        li.textContent = item;
        list.append(li);
      }
      return list;
    }

    if (block.type === 'callout') {
      const callout = document.createElement('div');
      callout.className = 'docs-callout';
      callout.dataset.tone = block.tone;

      const head = document.createElement('div');
      head.className = 'docs-callout-head';
      head.append(createSvgIcon(block.tone === 'security' ? 'shield' : block.tone));
      const title = document.createElement('strong');
      title.textContent = block.title;
      head.append(title);

      const body = document.createElement('p');
      body.textContent = block.text;
      callout.append(head, body);

      if (block.actionHref && block.actionLabel) {
        const actions = document.createElement('div');
        actions.className = 'docs-os-actions';

        const actionLink = document.createElement('a');
        actionLink.className = 'pill-btn is-active';
        actionLink.href = block.actionHref;
        actionLink.target = '_blank';
        actionLink.rel = 'noopener noreferrer';
        actionLink.textContent = block.actionLabel;

        actions.append(actionLink);
        callout.append(actions);
      }

      return callout;
    }

    if (block.type === 'os-tabs') {
      let currentOs: OsTarget = osPreference;
      const wrap = document.createElement('div');
      wrap.className = 'docs-os-tabs docs-code-tabs';

      const tabBar = document.createElement('div');
      tabBar.className = 'docs-tab-bar';
      tabBar.setAttribute('role', 'tablist');
      tabBar.setAttribute('aria-label', 'Operating system installer instructions');

      const panel = document.createElement('div');
      panel.setAttribute('role', 'tabpanel');

      const tabButtons = new Map<OsTarget, HTMLButtonElement>();

      const renderOsBody = (): void => {
        const activeTab = block.tabs.find((t) => t.id === currentOs) ?? block.tabs[0];
        for (const [id, btn] of tabButtons.entries()) {
          const active = id === activeTab.id;
          btn.classList.toggle('is-active', active);
          btn.setAttribute('aria-selected', active ? 'true' : 'false');
        }

        panel.replaceChildren();

        if (activeTab.downloadUrl && activeTab.downloadLabel) {
          const actions = document.createElement('div');
          actions.className = 'docs-os-actions';

          const primaryLink = document.createElement('a');
          primaryLink.className = 'pill-btn is-active';
          primaryLink.href = activeTab.downloadUrl;
          primaryLink.target = '_blank';
          primaryLink.rel = 'noopener noreferrer';
          primaryLink.textContent = activeTab.downloadLabel;
          actions.append(primaryLink);

          if (activeTab.secondaryUrl && activeTab.secondaryLabel) {
            const secondaryLink = document.createElement('a');
            secondaryLink.className = 'pill-btn';
            secondaryLink.href = activeTab.secondaryUrl;
            secondaryLink.target = '_blank';
            secondaryLink.rel = 'noopener noreferrer';
            secondaryLink.textContent = activeTab.secondaryLabel;
            actions.append(secondaryLink);
          }

          panel.append(actions);
        }

        const stepsList = document.createElement('ol');
        stepsList.className = 'docs-os-steps';
        for (const step of activeTab.steps) {
          const li = document.createElement('li');
          const title = document.createElement('strong');
          title.textContent = step.title;
          const desc = document.createElement('p');
          desc.textContent = step.detail;
          li.append(title, desc);

          if (step.command) {
            const preWrap = document.createElement('div');
            preWrap.className = 'docs-pre-wrap';
            const pre = document.createElement('pre');
            pre.className = 'docs-pre';
            const code = document.createElement('code');
            code.textContent = step.command;
            pre.append(code);
            const copyBtn = makeCopyButton(() => step.command ?? '', step.title);
            preWrap.append(pre, copyBtn);
            li.append(preWrap);
          }
          stepsList.append(li);
        }

        panel.append(stepsList);
      };

      for (const tab of block.tabs) {
        const btn = document.createElement('button');
        btn.type = 'button';
        btn.className = 'docs-tab-btn';
        btn.setAttribute('role', 'tab');
        btn.textContent = tab.label;
        btn.addEventListener('click', () => {
          currentOs = tab.id;
          osPreference = tab.id;
          renderOsBody();
        });
        tabButtons.set(tab.id, btn);
        tabBar.append(btn);
      }

      wrap.append(tabBar, panel);
      renderOsBody();
      return wrap;
    }

    if (block.type === 'code-tabs') {
      let currentTabId = block.tabs[0]?.id ?? '';
      const wrap = document.createElement('div');
      wrap.className = 'docs-code-tabs';

      const tabBar = document.createElement('div');
      tabBar.className = 'docs-tab-bar';
      tabBar.setAttribute('role', 'tablist');

      const panel = document.createElement('div');
      panel.setAttribute('role', 'tabpanel');

      const tabButtons = new Map<string, HTMLButtonElement>();

      const renderCodeBody = (): void => {
        const activeTab = block.tabs.find((t) => t.id === currentTabId) ?? block.tabs[0];
        if (!activeTab) {
          return;
        }
        for (const [id, btn] of tabButtons.entries()) {
          const active = id === activeTab.id;
          btn.classList.toggle('is-active', active);
          btn.setAttribute('aria-selected', active ? 'true' : 'false');
        }

        panel.replaceChildren();

        const cmdPre = document.createElement('pre');
        cmdPre.className = 'docs-pre';
        const cmdCode = document.createElement('code');
        cmdCode.textContent = activeTab.command;
        cmdPre.append(cmdCode);

        const copyBtn = makeCopyButton(() => activeTab.command, `${activeTab.label} command`);
        const cmdHead = document.createElement('div');
        cmdHead.className = 'docs-pre-actions';
        cmdHead.append(copyBtn);
        panel.append(cmdHead, cmdPre);

        if (activeTab.output) {
          const outPre = document.createElement('pre');
          outPre.className = 'docs-pre docs-pre-output';
          const outCode = document.createElement('code');
          outCode.textContent = activeTab.output;
          outPre.append(outCode);
          panel.append(outPre);
        }

        if (activeTab.caption) {
          const cap = document.createElement('p');
          cap.className = 'docs-caption';
          cap.textContent = activeTab.caption;
          panel.append(cap);
        }
      };

      for (const tab of block.tabs) {
        const btn = document.createElement('button');
        btn.type = 'button';
        btn.className = 'docs-tab-btn';
        btn.setAttribute('role', 'tab');
        btn.textContent = tab.label;
        btn.addEventListener('click', () => {
          currentTabId = tab.id;
          renderCodeBody();
        });
        tabButtons.set(tab.id, btn);
        tabBar.append(btn);
      }

      wrap.append(tabBar, panel);
      renderCodeBody();
      return wrap;
    }

    if (block.type === 'provider-ref') {
      let currentOs: OsTarget = osPreference;
      const wrap = document.createElement('div');
      wrap.className = 'docs-provider-ref';

      const controls = document.createElement('div');
      controls.className = 'docs-provider-ref-bar';

      const osTabs = document.createElement('div');
      osTabs.className = 'docs-os-tabs docs-tab-bar';
      osTabs.setAttribute('role', 'tablist');
      osTabs.setAttribute('aria-label', 'Provider credential path platform');

      const winBtn = document.createElement('button');
      winBtn.type = 'button';
      winBtn.className = 'docs-tab-btn';
      winBtn.setAttribute('role', 'tab');
      winBtn.textContent = 'Windows';

      const macBtn = document.createElement('button');
      macBtn.type = 'button';
      macBtn.className = 'docs-tab-btn';
      macBtn.setAttribute('role', 'tab');
      macBtn.textContent = 'macOS';

      osTabs.append(winBtn, macBtn);

      const jumpBar = document.createElement('div');
      jumpBar.className = 'pe-card-tags';
      jumpBar.setAttribute('aria-label', 'Quick jump to provider');

      const list = document.createElement('div');
      list.className = 'docs-provider-list';

      const rowTargets = new Map<string, HTMLElement>();

      for (const provider of PROVIDERS) {
        const jumpBtn = document.createElement('button');
        jumpBtn.type = 'button';
        jumpBtn.className = 'pill-btn';
        jumpBtn.textContent = `${provider.shortCode} ${provider.name}`;
        jumpBtn.addEventListener('click', () => {
          const target = rowTargets.get(provider.id);
          if (target) {
            target.scrollIntoView({
              behavior: prefersReducedMotion() ? 'auto' : 'smooth',
              block: 'start',
            });
          }
        });
        jumpBar.append(jumpBtn);
      }

      const renderProviderRows = (): void => {
        winBtn.classList.toggle('is-active', currentOs === 'windows');
        winBtn.setAttribute('aria-selected', currentOs === 'windows' ? 'true' : 'false');
        macBtn.classList.toggle('is-active', currentOs === 'macos');
        macBtn.setAttribute('aria-selected', currentOs === 'macos' ? 'true' : 'false');

        list.replaceChildren();
        rowTargets.clear();

        for (const provider of PROVIDERS) {
          const item = document.createElement('section');
          item.className = 'docs-provider-item';
          item.id = `ref-${provider.id}`;
          rowTargets.set(provider.id, item);

          const head = document.createElement('div');
          head.className = 'pe-card-head';

          const logo = document.createElement('img');
          logo.className = 'pe-card-logo';
          logo.src = provider.logoPath;
          logo.alt = '';
          logo.width = 22;
          logo.height = 22;
          logo.loading = 'lazy';

          const title = document.createElement('h3');
          title.textContent = provider.name;

          const code = document.createElement('span');
          code.className = 'pe-card-code';
          code.textContent = `${provider.shortCode} · ${provider.id}`;

          head.append(logo, title, code);

          const winTags = document.createElement('ul');
          winTags.className = 'pe-windows-list';
          for (const win of provider.windowsTracked) {
            const tag = document.createElement('li');
            tag.className = 'pe-tag';
            tag.textContent = win;
            winTags.append(tag);
          }

          const pathList = document.createElement('ul');
          pathList.className = 'pe-path-list';
          const paths = currentOs === 'windows' ? provider.windowsSources : provider.macosSources;
          for (const path of paths) {
            const li = document.createElement('li');
            li.className = 'pe-path-chip';
            const pathCode = document.createElement('code');
            pathCode.textContent = path;
            li.append(pathCode, makeCopyButton(() => path, `${provider.name} path`));
            pathList.append(li);
          }

          const endpoint = document.createElement('p');
          endpoint.className = 'docs-provider-endpoint';
          endpoint.textContent = provider.endpointSummary;

          const notes = document.createElement('p');
          notes.className = 'docs-provider-notes';
          notes.textContent = provider.notes;

          item.append(head, winTags, pathList, endpoint, notes);
          list.append(item);
        }
      };

      winBtn.addEventListener('click', () => {
        currentOs = 'windows';
        osPreference = 'windows';
        renderProviderRows();
      });
      macBtn.addEventListener('click', () => {
        currentOs = 'macos';
        osPreference = 'macos';
        renderProviderRows();
      });

      controls.append(osTabs, jumpBar);
      wrap.append(controls, list);
      renderProviderRows();
      return wrap;
    }

    const faq = document.createElement('div');
    faq.className = 'docs-faq';

    block.items.forEach((item, index) => {
      const faqItem = document.createElement('div');
      faqItem.className = 'docs-faq-item';

      const panelId = `faq-panel-${item.id}`;
      const trigger = document.createElement('button');
      trigger.type = 'button';
      trigger.className = 'docs-faq-trigger';
      const initiallyExpanded = index === 0;
      trigger.setAttribute('aria-expanded', initiallyExpanded ? 'true' : 'false');
      trigger.setAttribute('aria-controls', panelId);

      const qText = document.createElement('span');
      qText.textContent = item.question;
      trigger.append(qText, createSvgIcon('chevron'));

      const panel = document.createElement('div');
      panel.id = panelId;
      panel.className = 'docs-faq-panel';
      panel.hidden = !initiallyExpanded;

      for (const para of item.answer) {
        const p = document.createElement('p');
        p.textContent = para;
        panel.append(p);
      }

      if (item.command) {
        const pre = document.createElement('pre');
        pre.className = 'docs-pre';
        const code = document.createElement('code');
        code.textContent = item.command;
        pre.append(code);
        panel.append(pre, makeCopyButton(() => item.command ?? '', item.question));
      }

      trigger.addEventListener('click', () => {
        const nextOpen = trigger.getAttribute('aria-expanded') !== 'true';
        trigger.setAttribute('aria-expanded', nextOpen ? 'true' : 'false');
        panel.hidden = !nextOpen;
      });

      faqItem.append(trigger, panel);
      faq.append(faqItem);
    });

    return faq;
  };

  const renderActiveChapter = (): void => {
    clearCopyTimers();
    if (tocObserver) {
      tocObserver.disconnect();
      tocObserver = null;
    }

    const chapter = getDocsChapter(activeSlug);
    article.replaceChildren();
    toc.replaceChildren();

    const header = document.createElement('header');
    header.className = 'docs-article-head';
    const h1 = document.createElement('h1');
    h1.textContent = chapter.title;
    const summary = document.createElement('p');
    summary.className = 'docs-lead';
    summary.textContent = chapter.summary;
    header.append(h1, summary);

    const prose = document.createElement('div');
    prose.className = 'docs-prose';

    const tocTitle = document.createElement('h2');
    tocTitle.className = 'docs-toc-heading';
    tocTitle.textContent = 'On this page';
    const tocList = document.createElement('nav');
    tocList.setAttribute('aria-label', 'Section links');
    const tocLinks = new Map<string, HTMLAnchorElement>();
    const sectionEls: HTMLElement[] = [];

    for (const section of chapter.sections) {
      const sectionEl = document.createElement('section');
      sectionEl.id = section.id;
      sectionEl.className = 'docs-section';

      const h2 = document.createElement('h2');
      h2.textContent = section.title;
      sectionEl.append(h2);

      for (const block of section.blocks) {
        sectionEl.append(renderBlock(block));
      }

      prose.append(sectionEl);
      sectionEls.push(sectionEl);

      const tocLink = document.createElement('a');
      tocLink.className = 'docs-toc-link';
      tocLink.href = `#${section.id}`;
      tocLink.textContent = section.title;
      if (tocLinks.size === 0) {
        tocLink.classList.add('is-active');
      }
      tocLink.addEventListener('click', (ev) => {
        ev.preventDefault();
        for (const [id, link] of tocLinks.entries()) {
          link.classList.toggle('is-active', id === section.id);
        }
        sectionEl.scrollIntoView({
          behavior: prefersReducedMotion() ? 'auto' : 'smooth',
          block: 'start',
        });
      });
      tocLinks.set(section.id, tocLink);
      tocList.append(tocLink);
    }

    const chapterIdx = DOCS_CHAPTERS.findIndex((c) => c.slug === chapter.slug);
    const prevChapter = chapterIdx > 0 ? DOCS_CHAPTERS[chapterIdx - 1] : null;
    const nextChapter = chapterIdx < DOCS_CHAPTERS.length - 1 ? DOCS_CHAPTERS[chapterIdx + 1] : null;

    const pager = document.createElement('nav');
    pager.className = 'docs-pager';
    pager.setAttribute('aria-label', 'Chapter pagination');

    if (prevChapter) {
      const prevBtn = document.createElement('button');
      prevBtn.type = 'button';
      prevBtn.className = 'pill-btn';
      prevBtn.textContent = `Previous: ${prevChapter.title}`;
      prevBtn.addEventListener('click', () => navigateToChapter(prevChapter.slug));
      pager.append(prevBtn);
    }

    if (nextChapter) {
      const nextBtn = document.createElement('button');
      nextBtn.type = 'button';
      nextBtn.className = 'pill-btn is-active';
      nextBtn.textContent = `Next: ${nextChapter.title}`;
      nextBtn.addEventListener('click', () => navigateToChapter(nextChapter.slug));
      pager.append(nextBtn);
    }

    article.append(header, prose, pager);
    toc.append(tocTitle, tocList);

    if (typeof IntersectionObserver !== 'undefined' && sectionEls.length > 0) {
      tocObserver = new IntersectionObserver(
        (entries) => {
          const visible = entries.find((entry) => entry.isIntersecting);
          if (!visible) {
            return;
          }
          const activeSectionId = visible.target.id;
          for (const [id, link] of tocLinks.entries()) {
            link.classList.toggle('is-active', id === activeSectionId);
          }
        },
        { rootMargin: '-15% 0px -65% 0px', threshold: 0.05 },
      );

      for (const el of sectionEls) {
        tocObserver.observe(el);
      }
    }
  };

  updateNavFilter();
  renderActiveChapter();
  container.replaceChildren(shell);

  return () => {
    clearCopyTimers();
    if (tocObserver) {
      tocObserver.disconnect();
      tocObserver = null;
    }
    for (const cleanup of cleanups) {
      cleanup();
    }
    cleanups.length = 0;
    container.replaceChildren();
  };
}
