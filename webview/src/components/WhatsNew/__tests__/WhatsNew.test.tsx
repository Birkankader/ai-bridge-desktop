import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';

const update = vi.hoisted(() => ({ currentVersion: '0.14.0' as string | null }));
vi.mock('@/contexts/AppUpdateContext', () => ({ useAppUpdateOrNull: () => ({ currentVersion: update.currentVersion }) }));
const openGuide = vi.hoisted(() => vi.fn());
vi.mock('@/utils/openGuide', () => ({ openGuide }));

import { parseNotes, ReleaseNotes } from '../ReleaseNotes';
import { publishedOn } from '../WhatsNewDialog';
import { WhatsNewHost } from '../WhatsNewHost';
import {
  WHATS_NEW_KEY, markWhatsNewSeen, openWhatsNew, rememberUpdateNotes, resetWhatsNewForTests, whatsNewFor,
} from '../whatsNewStore';

const NOTES = [
  'This is a beta.',
  '',
  '- **The Board reviews your pull requests by itself.** Nothing is posted.',
  '- A switch turns it off, in `Settings`,',
  '  on the *Board* page.',
  '',
  'Not in this release: merging.',
].join('\n');

const stored = () => JSON.parse(localStorage.getItem(WHATS_NEW_KEY) ?? 'null');

beforeEach(() => {
  localStorage.clear();
  resetWhatsNewForTests();
  update.currentVersion = '0.14.0';
  openGuide.mockClear();
});
afterEach(cleanup);

describe('the kept notes', () => {
  it('are kept unseen for their version, and belong to no other version', () => {
    rememberUpdateNotes({ version: '0.14.0', notes: `  ${NOTES}\n`, date: '2026-11-02T10:00:00Z' });
    expect(whatsNewFor('0.14.0')).toEqual({ version: '0.14.0', notes: NOTES, date: '2026-11-02T10:00:00Z', seen: false });
    expect(whatsNewFor('0.13.0')).toBeNull();
    expect(whatsNewFor(null)).toBeNull();
    // A feed that writes the tag where the app writes the number means the same version.
    expect(whatsNewFor('v0.14.0')?.version).toBe('0.14.0');
  });

  it('keep nothing for an update without notes, and leave what was kept alone', () => {
    rememberUpdateNotes({ version: '0.14.0', notes: NOTES });
    rememberUpdateNotes({ version: '0.15.0', notes: '   ' });
    rememberUpdateNotes({ version: '0.15.0' });
    expect(whatsNewFor('0.14.0')?.notes).toBe(NOTES);
  });

  it('stay seen when the same install is reported again, and are unseen again for a newer one', () => {
    rememberUpdateNotes({ version: '0.14.0', notes: NOTES });
    markWhatsNewSeen('0.14.0');
    rememberUpdateNotes({ version: '0.14.0', notes: NOTES });
    expect(whatsNewFor('0.14.0')?.seen).toBe(true);
    rememberUpdateNotes({ version: '0.15.0', notes: 'Newer.' });
    expect(whatsNewFor('0.15.0')).toMatchObject({ notes: 'Newer.', seen: false });
    expect(whatsNewFor('0.14.0')).toBeNull();
  });

  it("keep an offered update's notes beside those of the running version, for the version after the restart", () => {
    rememberUpdateNotes({ version: '0.14.0', notes: NOTES });
    rememberUpdateNotes({ version: 'v0.15.0', notes: 'Newer.' }, '0.14.0');
    markWhatsNewSeen('0.14.0');
    // A second window tells of the same update; a newer one takes the place of the one never installed.
    rememberUpdateNotes({ version: 'v0.15.0', notes: 'Newer.' }, '0.14.0');
    rememberUpdateNotes({ version: '0.16.0', notes: 'Newest.' }, '0.14.0');
    resetWhatsNewForTests();
    expect(whatsNewFor('0.14.0')).toMatchObject({ notes: NOTES, seen: true });
    expect(whatsNewFor('0.15.0')).toBeNull();
    expect(whatsNewFor('0.16.0')).toMatchObject({ notes: 'Newest.', seen: false });

    // 0.16.0 runs now: its notes stay when the next update is offered, and the old ones go.
    rememberUpdateNotes({ version: '0.17.0', notes: 'Next.' }, '0.16.0');
    expect(whatsNewFor('0.16.0')?.notes).toBe('Newest.');
    expect(whatsNewFor('0.17.0')?.notes).toBe('Next.');
    expect(whatsNewFor('0.14.0')).toBeNull();
  });

  it('read a stored value that is not theirs as nothing, and cut notes that are far too long', () => {
    for (const bad of ['not json', '[]', '{"version":3,"notes":"x"}', '{"version":"0.14.0","notes":"  "}']) {
      localStorage.setItem(WHATS_NEW_KEY, bad);
      resetWhatsNewForTests();
      expect(whatsNewFor('0.14.0'), bad).toBeNull();
    }
    rememberUpdateNotes({ version: '0.14.0', notes: 'x'.repeat(50_000) });
    expect(whatsNewFor('0.14.0')?.notes).toHaveLength(20_000);
  });
});

describe('release notes', () => {
  it('numbers a list, and no line of a paragraph that only starts with a number', () => {
    expect(parseNotes('Adımlar:\n1. Aç\n2) Kaydet\n\n- not\n\n3. Kapat')).toEqual([
      { kind: 'paragraph', text: 'Adımlar:' },
      { kind: 'list', items: ['Aç', 'Kaydet'], from: 1 },
      { kind: 'list', items: ['not'] },
      { kind: 'list', items: ['Kapat'], from: 3 },
    ]);
    expect(parseNotes('Bu düzeltme\n12. sürümde geldi')).toEqual([{ kind: 'paragraph', text: 'Bu düzeltme 12. sürümde geldi' }]);
  });

  it('are cut into paragraphs, headings and lists, with a wrapped line joined to what it continues', () => {
    expect(parseNotes(`## Fixed\r\n${NOTES}`)).toEqual([
      { kind: 'heading', text: 'Fixed' },
      { kind: 'paragraph', text: 'This is a beta.' },
      { kind: 'list', items: [
        '**The Board reviews your pull requests by itself.** Nothing is posted.',
        'A switch turns it off, in `Settings`, on the *Board* page.',
      ] },
      { kind: 'paragraph', text: 'Not in this release: merging.' },
    ]);
  });

  it('draw bold, italic and code, and leave links, images and markup as the text they are', () => {
    const { container } = render(<ReleaseNotes notes={`${NOTES}\n\nSee [the docs](https://example.com) ![x](https://example.com/x.png) <img src=x onerror=alert(1)> 2 * 3 * 4`} />);
    expect(container.querySelector('strong')?.textContent).toBe('The Board reviews your pull requests by itself.');
    expect(container.querySelector('code')?.textContent).toBe('Settings');
    expect(container.querySelector('em')?.textContent).toBe('Board');
    expect(container.querySelectorAll('li')).toHaveLength(2);
    expect(container.querySelector('a, img')).toBeNull();
    expect(container.textContent).toContain('[the docs](https://example.com)');
    expect(container.textContent).toContain('<img src=x onerror=alert(1)> 2 * 3 * 4');
  });
});

describe('the published date', () => {
  it('is a day in the interface language, and nothing for a date that cannot be read', () => {
    expect(publishedOn('2026-11-02T10:00:00Z', 'en')).toBe('November 2, 2026');
    expect(publishedOn('2026-11-02T10:00:00Z', 'tr')).toBe('2 Kasım 2026');
    expect(publishedOn('soon', 'en')).toBeNull();
    expect(publishedOn(undefined, 'en')).toBeNull();
  });
});

describe('the host', () => {
  it('never opens by itself, shows the notes when asked, marks them seen, and closes', async () => {
    rememberUpdateNotes({ version: '0.14.0', notes: NOTES, date: '2026-11-02T10:00:00Z' });
    render(<WhatsNewHost />);
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(stored().seen).toBe(false);

    act(() => openWhatsNew());
    const dialog = await screen.findByRole('dialog', { name: "What's new in AI Bridge 0.14.0" });
    expect(dialog).toHaveTextContent('Published November 2, 2026');
    expect(dialog).toHaveTextContent('The Board reviews your pull requests by itself.');
    expect(stored().seen).toBe(true);
    expect(screen.getByRole('button', { name: 'Got it' })).toHaveFocus();

    fireEvent.click(screen.getByRole('button', { name: 'Got it' }));
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('shows them again when asked, and leads on to the guide', async () => {
    rememberUpdateNotes({ version: '0.14.0', notes: NOTES });
    markWhatsNewSeen('0.14.0');
    render(<WhatsNewHost />);
    expect(screen.queryByRole('dialog')).toBeNull();
    act(() => openWhatsNew());
    await screen.findByRole('dialog');
    fireEvent.click(screen.getByRole('button', { name: 'Open the guide' }));
    expect(openGuide).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('shows nothing for notes of another version, before the version is known, or with none kept', () => {
    render(<WhatsNewHost />);
    act(() => openWhatsNew());
    expect(screen.queryByRole('dialog')).toBeNull();
    cleanup();

    rememberUpdateNotes({ version: '0.15.0', notes: NOTES });
    render(<WhatsNewHost />);
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(stored().seen).toBe(false);
    cleanup();

    update.currentVersion = null;
    render(<WhatsNewHost />);
    expect(screen.queryByRole('dialog')).toBeNull();
  });
});
