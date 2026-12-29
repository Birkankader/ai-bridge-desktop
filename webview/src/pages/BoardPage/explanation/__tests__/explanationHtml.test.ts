import { beforeAll, describe, expect, it } from 'vitest';
import { i18n } from '@/i18n';
import type { BitbucketExplanation } from '@/shared';
import { chaptersOf } from '../chapters';
import { explanationHtml } from '../explanationHtml';
import { DONE, EXPLANATION } from './sample';

beforeAll(async () => { await i18n.loadNamespaces('explanation'); });

const html = (explanation: BitbucketExplanation = EXPLANATION, url: string | null = 'https://bitbucket.example.com/pr/7', title = 'Make thumbnails in the process', kind: 'pullRequest' | 'change' = 'pullRequest') =>
  explanationHtml({ t: i18n.getFixedT('en', 'explanation'), language: 'en', explanation, chapters: chaptersOf({ ...DONE, explanation }), title, kind, name: 'files · thumbs', url });

describe('an explanation saved as a file', () => {
  it('holds every chapter, with its code, its answers folded away and the questions that were asked', () => {
    const page = new DOMParser().parseFromString(html(), 'text/html');
    expect(page.querySelector('h1')?.textContent).toBe(EXPLANATION.parts.overview!.headline);
    expect([...page.querySelectorAll('nav a')].map(link => link.textContent)).toEqual(['Overview', 'What to know first', 'A picture is uploaded', 'A picture cannot be read', 'Decisions and risks', 'Check yourself']);
    for (const link of page.querySelectorAll('nav a')) expect(page.querySelector(link.getAttribute('href')!)).not.toBeNull();
    expect(page.querySelector('.line.added')?.textContent).toContain('with Image.open(source) as image:');
    expect(page.querySelector('.line.removed')?.textContent).toContain('"magick"');
    expect([...page.querySelectorAll('details .right')].map(each => each.textContent)).toEqual(['An error is raised in the workerThe queue tries the job again.']);
    expect(page.body.textContent).toContain('Is the old file removed?');
    // Every key has a text.
    expect(page.body.textContent).not.toMatch(/\b(?:overview|flow|quiz|decisions|chapter|code|export|source|concepts)\.[a-z]/);
  });

  it('says of a change without a pull request what it is, and never where it is on this computer', () => {
    const saved = html({ ...EXPLANATION, key: 'C:/Users/someone/files#thumbs' }, null, 'thumbs', 'change');
    expect(saved).not.toContain('C:/Users');
    const page = new DOMParser().parseFromString(saved, 'text/html');
    expect(page.querySelector('header')?.textContent).toContain('files · thumbs');
    expect(page.querySelector('footer')?.textContent).toContain('from the change');
  });

  it('runs nothing and asks nobody, whatever a text holds', () => {
    const evil = '<img src=x onerror=alert(1)><script>alert(1)</script> "x\' `<b>` **<i>**';
    const poison = <T,>(value: T): T => {
      if (typeof value === 'string') return (['side', 'kind', 'type', 'whySource', 'reasonSource'].includes(value) ? value : `${value}${evil}`) as T;
      if (Array.isArray(value)) return value.map(poison) as T;
      if (value && typeof value === 'object') {
        return Object.fromEntries(Object.entries(value).map(([key, each]) => [key, ['side', 'kind', 'type', 'whySource', 'reasonSource', 'change', 'explainedAt'].includes(key) ? each : poison(each)])) as T;
      }
      return value;
    };
    const page = new DOMParser().parseFromString(html(poison(EXPLANATION), 'javascript:alert(1)', evil), 'text/html');
    expect(page.querySelectorAll('script, img, iframe, link, object, form').length).toBe(0);
    for (const element of page.querySelectorAll('*')) {
      expect([...element.attributes].filter(attribute => attribute.name.startsWith('on'))).toEqual([]);
    }
    expect([...page.querySelectorAll('a')].every(link => link.getAttribute('href')!.startsWith('#'))).toBe(true);
    expect(page.querySelector('meta[http-equiv="Content-Security-Policy"]')?.getAttribute('content')).toBe("default-src 'none'; style-src 'unsafe-inline'");
  });
});
