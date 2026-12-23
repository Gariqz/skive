export interface ShowcaseSlide {
  image: string;
  alt: string;
  chromeLabel: string;
  title: string;
  caption: string;
}

const SLIDES: ReadonlyArray<ShowcaseSlide> = [
  {
    image: '/assets/proofs/01-notch-collapsed-dark.png',
    alt: 'Collapsed Skive top-edge notch showing three pinned provider quotas',
    chromeLabel: 'Collapsed Notch · 28 px',
    title: 'Tucked along the top display edge',
    caption:
      'Anchors at 28 to 30 px height and renders up to three pinned session quotas in tabular figures.',
  },
  {
    image: '/assets/proofs/02-island-expanded-dark.png',
    alt: 'Expanded dark Skive deck tracking Antigravity, Claude Code, and Codex quotas with Best Pool badge and sparklines',
    chromeLabel: 'Dark Deck · Zero-WARP',
    title: 'Two-column telemetry with sparklines and ETA',
    caption:
      'Compare remaining quota against elapsed window time, spot the Best Pool Now pill, and check burn-rate sparklines inline.',
  },
  {
    image: '/assets/proofs/03-island-expanded-light.png',
    alt: 'Expanded light Skive deck set to Used percentage mode',
    chromeLabel: 'Light Deck · Used',
    title: 'Adaptive daylight theme',
    caption:
      'Follows OS appearance or manual Light mode and switches every readout and collapsed pill between Left and Used.',
  },
  {
    image: '/assets/proofs/04-island-settings-providers.png',
    alt: 'Skive 15-provider settings table with Track and Notch switches',
    chromeLabel: 'Settings · Providers',
    title: 'Configure all 15 providers in one table',
    caption:
      'Enable local tracking, pin tools to the collapsed notch, and pick individual Antigravity or Claude buckets.',
  },
  {
    image: '/assets/proofs/05-island-states-stale-signedout.png',
    alt: 'Skive showing rate-limited cached data, stale warning, and signed-out recovery prompt',
    chromeLabel: 'Resilience · Offline & 429',
    title: 'Clear state when hosts stall or expire',
    caption:
      'Retains last-known-good figures during 429 cooldowns or outages while clearing revoked tokens immediately.',
  },
  {
    image: '/assets/proofs/04b-island-settings-behavior.png',
    alt: 'Skive behavior preferences for notch position, alerts, hotkey, monitor target, and login launch',
    chromeLabel: 'Settings · Behavior',
    title: 'Alerts, hotkeys, and monitor targeting',
    caption:
      'Tune notch placement, refresh cadence, quota alerts, skip splash, target monitor, and global summon hotkey.',
  },
];

function createChevronIcon(dir: 'prev' | 'next'): SVGSVGElement {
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

  const path = document.createElementNS(ns, 'path');
  path.setAttribute('d', dir === 'prev' ? 'M10 3.5L5.5 8L10 12.5' : 'M6 3.5L10.5 8L6 12.5');
  svg.append(path);
  return svg;
}

export interface CarouselSectionHandle {
  element: HTMLElement;
  viewport: HTMLElement;
  track: HTMLElement;
  slideCount: number;
  setProgress: (progress: number) => void;
  setSnapMode: (snapEnabled: boolean) => void;
  bindScrollToSlide: (fn: (index: number) => void) => void;
  destroy: () => void;
}

export function createCarouselSection(): CarouselSectionHandle {
  let activeIndex = 0;
  let scrollToSlideFn: (index: number) => void = () => {};

  const section = document.createElement('section');
  section.id = 'showcase';
  section.className = 'showcase-section';
  section.setAttribute('aria-labelledby', 'showcase-heading');

  const container = document.createElement('div');
  container.className = 'container';

  const head = document.createElement('div');
  head.className = 'section-head';

  const headCopy = document.createElement('div');
  headCopy.className = 'section-head-copy';

  const h2 = document.createElement('h2');
  h2.id = 'showcase-heading';
  h2.className = 'section-title';
  h2.textContent = 'Every surface rendered natively';

  const lead = document.createElement('p');
  lead.className = 'section-lead';
  lead.textContent =
    'Deterministic headless captures of the collapsed notch, expanded deck, provider matrix, and 429 recovery states.';

  headCopy.append(h2, lead);

  const toolbar = document.createElement('div');
  toolbar.className = 'showcase-toolbar';

  const counter = document.createElement('span');
  counter.className = 'showcase-counter';
  counter.textContent = `1 / ${SLIDES.length}`;

  const prevBtn = document.createElement('button');
  prevBtn.type = 'button';
  prevBtn.className = 'showcase-nav-btn';
  prevBtn.setAttribute('aria-label', 'Previous screenshot');
  prevBtn.append(createChevronIcon('prev'));

  const nextBtn = document.createElement('button');
  nextBtn.type = 'button';
  nextBtn.className = 'showcase-nav-btn';
  nextBtn.setAttribute('aria-label', 'Next screenshot');
  nextBtn.append(createChevronIcon('next'));

  toolbar.append(counter, prevBtn, nextBtn);
  head.append(headCopy, toolbar);

  const viewport = document.createElement('div');
  viewport.className = 'showcase-viewport';
  viewport.tabIndex = 0;
  viewport.setAttribute('role', 'region');
  viewport.setAttribute('aria-label', 'Skive interface proof gallery');

  const track = document.createElement('div');
  track.className = 'showcase-track';

  const dotsWrap = document.createElement('div');
  dotsWrap.className = 'showcase-dots';
  dotsWrap.setAttribute('role', 'group');
  dotsWrap.setAttribute('aria-label', 'Slide indicators');

  const dotButtons: HTMLButtonElement[] = [];

  SLIDES.forEach((slide, idx) => {
    const article = document.createElement('article');
    article.className = 'showcase-slide';

    const chrome = document.createElement('div');
    chrome.className = 'showcase-chrome';

    const bar = document.createElement('div');
    bar.className = 'showcase-chrome-bar';
    const chromeDots = document.createElement('div');
    chromeDots.className = 'showcase-chrome-dots';
    chromeDots.append(
      document.createElement('span'),
      document.createElement('span'),
      document.createElement('span'),
    );
    const chromeLabel = document.createElement('span');
    chromeLabel.className = 'showcase-chrome-label';
    chromeLabel.textContent = slide.chromeLabel;
    bar.append(chromeDots, chromeLabel);

    const shotFrame = document.createElement('div');
    shotFrame.className = 'showcase-shot-frame';
    const img = document.createElement('img');
    img.className = 'showcase-shot';
    img.src = slide.image;
    img.alt = slide.alt;
    img.loading = idx === 0 ? 'eager' : 'lazy';
    shotFrame.append(img);

    chrome.append(bar, shotFrame);

    const caption = document.createElement('div');
    caption.className = 'showcase-caption';
    const h3 = document.createElement('h3');
    h3.textContent = slide.title;
    const p = document.createElement('p');
    p.textContent = slide.caption;
    caption.append(h3, p);

    article.append(chrome, caption);
    track.append(article);

    const dot = document.createElement('button');
    dot.type = 'button';
    dot.className = idx === 0 ? 'showcase-dot is-active' : 'showcase-dot';
    dot.setAttribute('aria-label', `Go to slide ${idx + 1}: ${slide.title}`);
    dot.setAttribute('aria-pressed', idx === 0 ? 'true' : 'false');
    dot.addEventListener('click', () => {
      scrollToSlideFn(idx);
    });
    dotButtons.push(dot);
    dotsWrap.append(dot);
  });

  viewport.append(track);

  const footer = document.createElement('div');
  footer.className = 'showcase-footer';
  const progressTrack = document.createElement('div');
  progressTrack.className = 'showcase-progress';
  const progressFill = document.createElement('div');
  progressFill.className = 'showcase-progress-fill';
  progressTrack.append(progressFill);
  footer.append(progressTrack, dotsWrap);

  container.append(head, viewport, footer);
  section.append(container);

  const updateActiveUi = (index: number, exactProgress?: number): void => {
    activeIndex = Math.max(0, Math.min(SLIDES.length - 1, index));
    counter.textContent = `${activeIndex + 1} / ${SLIDES.length}`;
    prevBtn.disabled = activeIndex === 0;
    nextBtn.disabled = activeIndex === SLIDES.length - 1;

    const pct =
      exactProgress !== undefined
        ? Math.max(1 / SLIDES.length, Math.min(1, 1 / SLIDES.length + exactProgress * (1 - 1 / SLIDES.length))) * 100
        : ((activeIndex + 1) / SLIDES.length) * 100;
    progressFill.style.width = `${pct.toFixed(1)}%`;

    dotButtons.forEach((dot, i) => {
      const active = i === activeIndex;
      dot.classList.toggle('is-active', active);
      dot.setAttribute('aria-pressed', active ? 'true' : 'false');
    });
  };

  updateActiveUi(0);

  const onPrev = (): void => {
    scrollToSlideFn(Math.max(0, activeIndex - 1));
  };

  const onNext = (): void => {
    scrollToSlideFn(Math.min(SLIDES.length - 1, activeIndex + 1));
  };

  const onKeyDown = (ev: KeyboardEvent): void => {
    if (ev.key === 'ArrowLeft') {
      ev.preventDefault();
      onPrev();
    } else if (ev.key === 'ArrowRight') {
      ev.preventDefault();
      onNext();
    }
  };

  const onSnapScroll = (): void => {
    if (!viewport.classList.contains('is-snap-mode')) {
      return;
    }
    const maxScroll = Math.max(1, viewport.scrollWidth - viewport.clientWidth);
    const ratio = viewport.scrollLeft / maxScroll;
    const idx = Math.round(ratio * (SLIDES.length - 1));
    updateActiveUi(idx, ratio);
  };

  prevBtn.addEventListener('click', onPrev);
  nextBtn.addEventListener('click', onNext);
  viewport.addEventListener('keydown', onKeyDown);
  viewport.addEventListener('scroll', onSnapScroll, { passive: true });

  return {
    element: section,
    viewport,
    track,
    slideCount: SLIDES.length,
    setProgress(progress: number): void {
      const clamped = Math.max(0, Math.min(1, progress));
      const idx = Math.round(clamped * (SLIDES.length - 1));
      updateActiveUi(idx, clamped);
    },
    setSnapMode(snapEnabled: boolean): void {
      viewport.classList.toggle('is-snap-mode', snapEnabled);
      if (snapEnabled) {
        onSnapScroll();
      }
    },
    bindScrollToSlide(fn: (index: number) => void): void {
      scrollToSlideFn = fn;
    },
    destroy(): void {
      prevBtn.removeEventListener('click', onPrev);
      nextBtn.removeEventListener('click', onNext);
      viewport.removeEventListener('keydown', onKeyDown);
      viewport.removeEventListener('scroll', onSnapScroll);
    },
  };
}
