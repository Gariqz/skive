import { RELEASE_INFO } from '../data/releases';

export interface FooterHandle {
  element: HTMLElement;
  destroy: () => void;
}

export function createFooter(onNavigate: (target: string) => void): FooterHandle {
  const footer = document.createElement('footer');
  footer.className = 'site-footer';

  const inner = document.createElement('div');
  inner.className = 'container site-footer-inner';

  const brand = document.createElement('div');
  brand.className = 'footer-brand';
  const p = document.createElement('p');
  p.textContent = `Skive ${RELEASE_INFO.version}. Zero-WARP Win32 and AppKit AI coding quota monitor. MIT License.`;
  brand.append(p);

  const links = document.createElement('ul');
  links.className = 'footer-links';

  const items: ReadonlyArray<{ label: string; href: string; external?: boolean }> = [
    { label: 'Providers', href: '/#providers' },
    { label: 'Installers', href: '/#download' },
    { label: 'Documentation', href: '/docs' },
    { label: 'Privacy & Security', href: '/docs/privacy-security' },
    { label: 'GitHub', href: RELEASE_INFO.repoUrl, external: true },
  ];

  for (const item of items) {
    const li = document.createElement('li');
    const a = document.createElement('a');
    a.href = item.href;
    a.textContent = item.label;
    if (item.external) {
      a.target = '_blank';
      a.rel = 'noopener noreferrer';
    }
    li.append(a);
    links.append(li);
  }

  inner.append(brand, links);
  footer.append(inner);

  const onFooterClick = (ev: MouseEvent): void => {
    const anchor = (ev.target as HTMLElement | null)?.closest<HTMLAnchorElement>('a');
    if (!anchor || anchor.target === '_blank') {
      return;
    }
    const href = anchor.getAttribute('href');
    if (href && !href.startsWith('http')) {
      ev.preventDefault();
      onNavigate(href);
    }
  };
  footer.addEventListener('click', onFooterClick);

  return {
    element: footer,
    destroy(): void {
      footer.removeEventListener('click', onFooterClick);
    },
  };
}
