import '@fontsource-variable/geist';
import '@fontsource-variable/geist-mono';

import './styles/tokens.css';
import './styles/base.css';
import './styles/surfaces.css';
import './styles/landing.css';
import './styles/docs.css';

import { createLiveNotch } from './components/live-notch';
import { mountProviderExplorer } from './components/provider-explorer';
import { getDocsChapter } from './data/docs';
import { createScrollEngine, type ScrollEngineController } from './motion/scroll-engine';
import { createBenchmarksSection } from './sections/benchmarks';
import { createCarouselSection } from './sections/carousel';
import { createFooter } from './sections/footer';
import { createHeader } from './sections/header';
import { createHeroSection } from './sections/hero';
import { createInstallersSection } from './sections/installers';
import { mountDocsView } from './views/docs';

interface ParsedRoute {
  view: 'landing' | 'docs';
  slug?: string;
  hash?: string;
}

function parseUrl(urlStr: string): ParsedRoute {
  const url = new URL(urlStr, window.location.origin);
  const path = url.pathname.replace(/\/+$/, '') || '/';
  if (path === '/docs') {
    return { view: 'docs' };
  }
  if (path.startsWith('/docs/')) {
    const slug = decodeURIComponent(path.slice('/docs/'.length));
    return { view: 'docs', slug: slug || undefined };
  }
  return {
    view: 'landing',
    hash: url.hash || undefined,
  };
}

function createProviderSection(mountExplorer: (container: HTMLElement) => () => void): {
  element: HTMLElement;
  destroy: () => void;
} {
  const section = document.createElement('section');
  section.id = 'providers';
  section.className = 'providers-section';
  section.setAttribute('aria-labelledby', 'providers-heading');

  const container = document.createElement('div');
  container.className = 'container';

  const head = document.createElement('div');
  head.className = 'section-head';
  const headCopy = document.createElement('div');
  headCopy.className = 'section-head-copy';

  const h2 = document.createElement('h2');
  h2.id = 'providers-heading';
  h2.className = 'section-title';
  h2.textContent = 'Fifteen providers with read-only local discovery';

  const lead = document.createElement('p');
  lead.className = 'section-lead';
  lead.textContent =
    'Inspect which CLI sessions, environment keys, DPAPI vaults, Keychain entries, SQLite stores, and local probes Skive checks on Windows and macOS.';

  headCopy.append(h2, lead);
  head.append(headCopy);

  const explorerMount = document.createElement('div');
  const unmountExplorer = mountExplorer(explorerMount);

  container.append(head, explorerMount);
  section.append(container);

  return {
    element: section,
    destroy: unmountExplorer,
  };
}

const SHOWCASE_NOTCH_CAPTIONS: ReadonlyArray<string> = [
  'Live notch · 4-bar mark',
  'Dark deck · Zero-WARP',
  'Light deck · Used mode',
  'Settings · 15 providers',
  'Resilience · 429 cache',
  'Settings · Behavior',
];

function bootstrap(): void {
  const root = document.getElementById('app');
  if (!root) {
    return;
  }

  let activeView: 'landing' | 'docs' | null = null;
  let activeCleanup: (() => void) | null = null;
  let scrollEngine: ScrollEngineController | null = null;

  const skipLink = document.createElement('a');
  skipLink.className = 'skip-link';
  skipLink.href = '#main-content';
  skipLink.textContent = 'Skip to content';

  const mainOutlet = document.createElement('div');
  mainOutlet.className = 'app-outlet';

  const navigate = (target: string, replace = false): void => {
    const parsed = parseUrl(target);
    const fullTarget = target.startsWith('/') ? target : `/${target}`;
    const currentFull = `${window.location.pathname}${window.location.search}${window.location.hash}`;
    if (replace) {
      window.history.replaceState(null, '', fullTarget);
    } else if (currentFull !== fullTarget) {
      window.history.pushState(null, '', fullTarget);
    }
    renderRoute(parsed);
  };

  const header = createHeader((target) => navigate(target));
  const liveNotch = createLiveNotch((target) => navigate(target));
  const footer = createFooter((target) => navigate(target));

  root.replaceChildren(skipLink, header.element, liveNotch.element, mainOutlet, footer.element);

  const scrollToHash = (hash?: string): void => {
    if (!hash) {
      window.scrollTo({ top: 0, behavior: 'auto' });
      return;
    }
    const targetEl = document.querySelector<HTMLElement>(hash);
    if (!targetEl) {
      return;
    }
    window.requestAnimationFrame(() => {
      if (scrollEngine) {
        scrollEngine.scrollTo(targetEl);
      } else {
        targetEl.scrollIntoView({ behavior: 'auto', block: 'start' });
      }
    });
  };

  const mountLanding = (hash?: string): void => {
    activeCleanup?.();
    activeCleanup = null;
    scrollEngine = null;

    const hero = createHeroSection((target) => navigate(target));
    const carousel = createCarouselSection();
    const providers = createProviderSection(mountProviderExplorer);
    const benchmarks = createBenchmarksSection();
    const installers = createInstallersSection((target) => navigate(target));

    const landingMain = document.createElement('main');
    landingMain.id = 'main-content';
    landingMain.tabIndex = -1;
    landingMain.append(
      hero.element,
      carousel.element,
      providers.element,
      benchmarks.element,
      installers.element,
    );

    mainOutlet.replaceChildren(landingMain);

    const engine = createScrollEngine({
      heroSection: hero.element,
      carouselSection: carousel.element,
      providersSection: providers.element,
      benchmarksSection: benchmarks.element,
      downloadSection: installers.element,
      carouselViewport: carousel.viewport,
      carouselTrack: carousel.track,
      slideCount: carousel.slideCount,
      onHeroScroll: (progress) => hero.stage.setScrollProgress(progress),
      onCarouselProgress: (progress) => {
        carousel.setProgress(progress);
        const slideIdx = Math.max(
          0,
          Math.min(
            SHOWCASE_NOTCH_CAPTIONS.length - 1,
            Math.round(progress * (carousel.slideCount - 1)),
          ),
        );
        liveNotch.setShowcaseCaption(SHOWCASE_NOTCH_CAPTIONS[slideIdx]);
      },
      onCarouselModeChange: (isPinnedDesktop) => carousel.setSnapMode(!isPinnedDesktop),
      onSectionChange: (section) => liveNotch.setActiveSection(section),
    });

    scrollEngine = engine;
    carousel.bindScrollToSlide((index) => engine.scrollToSlide(index));

    liveNotch.bindStage(hero.stage);
    liveNotch.setRouteContext('landing');
    if (!hash) {
      liveNotch.setActiveSection('hero');
    }

    activeView = 'landing';
    document.title = 'Skive — Zero-WARP native AI coding quota monitor';

    activeCleanup = () => {
      liveNotch.bindStage(null);
      engine.destroy();
      hero.destroy();
      carousel.destroy();
      providers.destroy();
      benchmarks.destroy();
      installers.destroy();
    };

    scrollToHash(hash);
  };

  const mountDocs = (slug?: string): void => {
    activeCleanup?.();
    activeCleanup = null;
    scrollEngine = null;

    const docsContainer = document.createElement('div');
    mainOutlet.replaceChildren(docsContainer);

    liveNotch.bindStage(null);
    liveNotch.setRouteContext('docs', getDocsChapter(slug).title);

    const unmountDocs = mountDocsView(docsContainer, slug, (nextSlug) => {
      const nextUrl = `/docs/${encodeURIComponent(nextSlug)}`;
      if (window.location.pathname !== nextUrl) {
        window.history.pushState(null, '', nextUrl);
      }
      liveNotch.setRouteContext('docs', getDocsChapter(nextSlug).title);
      document.title = 'Documentation — Skive';
    });

    const docsMainEl = docsContainer.querySelector<HTMLElement>('.docs-main');
    if (docsMainEl) {
      docsMainEl.id = 'main-content';
      docsMainEl.tabIndex = -1;
    }

    activeView = 'docs';
    document.title = 'Documentation — Skive';
    window.scrollTo({ top: 0, behavior: 'auto' });

    activeCleanup = () => {
      unmountDocs();
    };
  };

  const renderRoute = (parsed: ParsedRoute): void => {
    header.setActivePath(window.location.pathname);

    if (parsed.view === 'docs') {
      mountDocs(parsed.slug);
      return;
    }

    if (activeView === 'landing') {
      scrollToHash(parsed.hash);
      return;
    }

    mountLanding(parsed.hash);
  };

  window.addEventListener('popstate', () => {
    renderRoute(parseUrl(window.location.href));
  });

  renderRoute(parseUrl(window.location.href));
}

bootstrap();
