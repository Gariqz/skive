import gsap from 'gsap';
import { ScrollTrigger } from 'gsap/ScrollTrigger';
import Lenis from 'lenis';

gsap.registerPlugin(ScrollTrigger);

export type ScrollSectionId = 'hero' | 'showcase' | 'providers' | 'benchmarks' | 'download';

export interface ScrollEngineOptions {
  heroSection: HTMLElement | null;
  carouselSection: HTMLElement | null;
  providersSection?: HTMLElement | null;
  benchmarksSection?: HTMLElement | null;
  downloadSection?: HTMLElement | null;
  carouselViewport: HTMLElement | null;
  carouselTrack: HTMLElement | null;
  slideCount: number;
  onHeroScroll?: (progress: number) => void;
  onCarouselProgress?: (progress: number) => void;
  onCarouselModeChange?: (isPinnedDesktop: boolean) => void;
  onSectionChange?: (section: ScrollSectionId) => void;
}

export interface ScrollEngineController {
  scrollTo: (target: string | number | HTMLElement) => void;
  scrollToSlide: (index: number) => void;
  refresh: () => void;
  destroy: () => void;
}

function prefersReducedMotion(): boolean {
  if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') {
    return false;
  }
  return window.matchMedia('(prefers-reduced-motion: reduce)').matches;
}

function shouldUsePinnedHorizontal(): boolean {
  if (typeof window === 'undefined') {
    return false;
  }
  if (prefersReducedMotion()) {
    return false;
  }
  if (window.innerWidth < 960) {
    return false;
  }
  const coarsePointer =
    typeof window.matchMedia === 'function' && window.matchMedia('(pointer: coarse)').matches;
  if (coarsePointer && navigator.maxTouchPoints > 0) {
    return false;
  }
  return true;
}

export function createScrollEngine(options: ScrollEngineOptions): ScrollEngineController {
  const reduced = prefersReducedMotion();
  let lenis: Lenis | null = null;
  let tickerCallback: ((time: number) => void) | null = null;
  let horizontalTrigger: ScrollTrigger | null = null;
  let gsapCtx: gsap.Context | null = null;
  let isPinnedDesktop = shouldUsePinnedHorizontal();

  const onLenisScroll = (): void => {
    ScrollTrigger.update();
  };

  if (!reduced) {
    lenis = new Lenis({
      duration: 1.05,
      easing: (t: number) => Math.min(1, 1.001 - Math.pow(2, -10 * t)),
      smoothWheel: true,
      touchMultiplier: 1.2,
    });

    lenis.on('scroll', onLenisScroll);

    tickerCallback = (time: number) => {
      lenis?.raf(time * 1000);
    };
    gsap.ticker.add(tickerCallback);
    gsap.ticker.lagSmoothing(0);
  }

  const setupTriggers = (): void => {
    horizontalTrigger = null;
    gsapCtx?.revert();
    isPinnedDesktop = shouldUsePinnedHorizontal();
    options.onCarouselModeChange?.(isPinnedDesktop);

    gsapCtx = gsap.context(() => {
      if (options.heroSection && options.onHeroScroll) {
        ScrollTrigger.create({
          trigger: options.heroSection,
          start: 'top top',
          end: 'bottom top',
          scrub: true,
          onUpdate: (self) => {
            options.onHeroScroll?.(self.progress);
          },
        });
      }

      if (options.onSectionChange) {
        const sections: Array<{ id: ScrollSectionId; el: HTMLElement | null | undefined }> = [
          { id: 'hero', el: options.heroSection },
          { id: 'showcase', el: options.carouselSection },
          { id: 'providers', el: options.providersSection },
          { id: 'benchmarks', el: options.benchmarksSection },
          { id: 'download', el: options.downloadSection },
        ];
        for (const entry of sections) {
          if (!entry.el) {
            continue;
          }
          ScrollTrigger.create({
            trigger: entry.el,
            start: 'top 42%',
            end: 'bottom 42%',
            onEnter: () => options.onSectionChange?.(entry.id),
            onEnterBack: () => options.onSectionChange?.(entry.id),
          });
        }
      }

      if (!reduced && options.heroSection) {
        const heroItems = options.heroSection.querySelectorAll('.hero-copy > *');
        if (heroItems.length > 0) {
          gsap.fromTo(
            heroItems,
            { y: 10, opacity: 0.92 },
            {
              y: 0,
              opacity: 1,
              duration: 0.48,
              stagger: 0.045,
              ease: 'power3.out',
              clearProps: 'transform,opacity',
            },
          );
        }
      }

      if (
        isPinnedDesktop &&
        options.carouselSection &&
        options.carouselViewport &&
        options.carouselTrack
      ) {
        const viewport = options.carouselViewport;
        const track = options.carouselTrack;

        const getDistance = (): number => Math.max(0, track.scrollWidth - viewport.clientWidth);

        if (getDistance() > 24) {
          const tween = gsap.to(track, {
            x: () => -getDistance(),
            ease: 'none',
            scrollTrigger: {
              trigger: options.carouselSection,
              pin: true,
              pinSpacing: true,
              scrub: 0.65,
              anticipatePin: 1,
              invalidateOnRefresh: true,
              start: 'top top+=64',
              end: () => `+=${getDistance()}`,
              onUpdate: (self) => {
                options.onCarouselProgress?.(self.progress);
              },
            },
          });
          horizontalTrigger = tween.scrollTrigger ?? null;
        }
      } else if (options.carouselTrack) {
        gsap.set(options.carouselTrack, { clearProps: 'transform' });
      }
    });
  };

  setupTriggers();

  let resizeTimer: number | null = null;
  const onResize = (): void => {
    if (resizeTimer !== null) {
      window.clearTimeout(resizeTimer);
    }
    resizeTimer = window.setTimeout(() => {
      const nextPinned = shouldUsePinnedHorizontal();
      if (nextPinned !== isPinnedDesktop) {
        setupTriggers();
      } else {
        ScrollTrigger.refresh();
      }
    }, 180);
  };

  window.addEventListener('resize', onResize, { passive: true });

  return {
    scrollTo(target: string | number | HTMLElement): void {
      if (lenis) {
        lenis.scrollTo(target, { offset: -64 });
        return;
      }
      if (typeof target === 'number') {
        window.scrollTo({ top: target, behavior: reduced ? 'auto' : 'smooth' });
      } else if (typeof target === 'string') {
        const el = document.querySelector<HTMLElement>(target);
        el?.scrollIntoView({ behavior: reduced ? 'auto' : 'smooth', block: 'start' });
      } else {
        target.scrollIntoView({ behavior: reduced ? 'auto' : 'smooth', block: 'start' });
      }
    },
    scrollToSlide(index: number): void {
      const clamped = Math.max(0, Math.min(options.slideCount - 1, index));
      if (isPinnedDesktop && horizontalTrigger) {
        const ratio = options.slideCount > 1 ? clamped / (options.slideCount - 1) : 0;
        const targetY =
          horizontalTrigger.start + (horizontalTrigger.end - horizontalTrigger.start) * ratio;
        if (lenis) {
          lenis.scrollTo(targetY);
        } else {
          window.scrollTo({ top: targetY, behavior: 'smooth' });
        }
        return;
      }

      if (options.carouselViewport && options.carouselTrack) {
        const slide = options.carouselTrack.children.item(clamped) as HTMLElement | null;
        if (slide) {
          options.carouselViewport.scrollTo({
            left: slide.offsetLeft - options.carouselViewport.offsetLeft,
            behavior: reduced ? 'auto' : 'smooth',
          });
        }
      }
    },
    refresh(): void {
      ScrollTrigger.refresh();
    },
    destroy(): void {
      window.removeEventListener('resize', onResize);
      if (resizeTimer !== null) {
        window.clearTimeout(resizeTimer);
      }
      if (tickerCallback) {
        gsap.ticker.remove(tickerCallback);
        tickerCallback = null;
      }
      horizontalTrigger = null;
      gsapCtx?.revert();
      gsapCtx = null;
      if (lenis) {
        lenis.off('scroll', onLenisScroll);
        lenis.destroy();
        lenis = null;
      }
    },
  };
}
