import { describe, expect, it } from 'vitest';
import i18n from '../config';
import { resources } from './allCatalogs';

/**
 * One thing has one name wherever a person reads it. Four of them had more: the helpers a chat
 * hands work to were "agents", like the programs a chat runs on; the page with the Jira issues and
 * the pull requests was "the board", like a board of Jira; the place a chat works in was an
 * environment here and a workspace there; and a message for later was "planned" in one place and
 * "scheduled" in the next.
 */

const LOCALES = ['tr', 'en'] as const;

/** Every text of one language that [of] picks, as `namespace:key: text`. */
function texts(locale: string, of: RegExp = /./): string[] {
  const found: string[] = [];
  const walk = (node: unknown, key: string) => {
    if (typeof node === 'string') { if (of.test(key)) found.push(`${key}: ${node}`); }
    else for (const [name, child] of Object.entries(node as object)) walk(child, key.includes(':') ? `${key}.${name}` : `${key}:${name}`);
  };
  for (const [namespace, catalog] of Object.entries(resources[locale])) walk(catalog, namespace);
  return found;
}

describe('a helper that a chat hands work to', () => {
  it.each([['tr', 'Alt ajanlar'], ['en', 'Subagents']])('has one name on its tab, in the settings and in the command palette (%s)', (locale, name) => {
    const t = i18n.getFixedT(locale);
    for (const key of ['teams:tabs.agents', 'settings:agents.title', 'shell:palette.agents']) expect(t(key), key).toBe(name);
    expect(t('shell:rail.teams')).toContain(name);
    expect(t('guide:topics.agents.try')).toContain(name);
  });

  it('is no "child agent"', () => {
    expect(texts('en').filter((text) => /child agent/i.test(text))).toEqual([]);
  });
});

describe('the page with the Jira issues and the pull requests', () => {
  it.each(LOCALES)('has the name of its row in the rail, which no other text types (%s)', (locale) => {
    const t = i18n.getFixedT(locale);
    const name = t('shell:rail.board');
    expect(t('board:title')).toBe(name);
    expect(texts(locale).filter((text) => text.includes(name))).toEqual([`shell:rail.board: ${name}`]);
    expect(texts(locale).filter((text) => /Pano sayfası|Board page/i.test(text))).toEqual([]);
  });
});

describe('the place a chat works in', () => {
  // The same window said workspace, environment and project for one folder.
  it.each([['tr', /çalışma alan/i], ['en', /\bworkspaces?\b/i]] as const)('is an environment, a project or a folder, never a workspace (%s)', (locale, word) => {
    expect(texts(locale).filter((text) => word.test(text.slice(text.indexOf(' '))))).toEqual([]);
  });
});

describe('a message or a task for later', () => {
  const ABOUT = /^(?:tasks:|chat:(?:scheduledMessages|autoResume)\.|commandPalette:(?:context\.scheduleSend|scheduleSend\.)|guide:topics\.scheduled\.|shell:rail\.scheduled)/;

  it.each(LOCALES)('is scheduled, never planned and never a reservation (%s)', (locale) => {
    expect(texts(locale, ABOUT).length).toBeGreaterThan(60);
    expect(texts(locale, ABOUT).filter((text) => /planla|planned|reserv|rezerv/i.test(text.slice(text.indexOf(' '))))).toEqual([]);
  });
});
