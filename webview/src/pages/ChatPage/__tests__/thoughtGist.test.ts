import { describe, expect, it } from 'vitest';
import { liveThought, thoughtGist } from '../thoughtGist';

describe('thoughtGist', () => {
  it('is empty for a thought with no words', () => {
    expect(thoughtGist('')).toBe('');
    expect(thoughtGist(' \n\n ')).toBe('');
  });

  it('keeps a short thought whole, as plain words', () => {
    expect(thoughtGist('## Plan\n- Read `pom.xml`\n- **Then** build it'))
      .toBe('Plan Read pom.xml Then build it');
  });

  it('keeps the whole sentences a long thought ends with', () => {
    const opening = 'The user asks why the build fails on this computer. '.repeat(20);
    const gist = thoughtGist(`${opening}\n\nGradle uses its own trust store. I will look for it in the home folder.`);
    expect(gist.endsWith('Gradle uses its own trust store. I will look for it in the home folder.')).toBe(true);
    expect(gist.startsWith('The user asks')).toBe(true);
    expect(gist.length).toBeLessThanOrEqual(220);
  });

  it('cuts one endless sentence at a word', () => {
    const gist = thoughtGist('certificate '.repeat(60));
    expect(gist.endsWith('certificate…')).toBe(true);
    expect(gist.length).toBeLessThanOrEqual(221);
  });

  it('does not split a path or a version at its dots', () => {
    expect(thoughtGist('Read src/app.config.ts at v1.2.3 now')).toBe('Read src/app.config.ts at v1.2.3 now');
  });
});

describe('liveThought', () => {
  it('shows a short thought from its start, line by line', () => {
    expect(liveThought('First.\n\n- second')).toBe('First.\nsecond');
  });

  it('keeps its start still while words arrive, and then moves on in one step', () => {
    const words = (count: number) => Array.from({ length: count }, (_, at) => `w${at}`).join(' ');
    const before = liveThought(words(250));
    expect(words(250).endsWith(before)).toBe(true);
    expect(liveThought(`${words(250)} w250`)).toBe(`${before} w250`);
    expect(liveThought(words(2_000)).length).toBeLessThanOrEqual(800);
  });
});
