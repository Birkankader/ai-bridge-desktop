import { afterEach, describe, expect, it, vi } from 'vitest';
import { SessionMetaDto } from '@/dto';
import {
  DEFAULT_RAIL_VIEW,
  applyRailView,
  isCustomRailView,
  newestArchivedFirst,
  readRailView,
  writeRailView,
  type RailView,
} from '../railView';

function chat(id: string, fields: { title?: string; created?: string; updated?: string; harness?: SessionMetaDto['harness'] } = {}) {
  return Object.assign(new SessionMetaDto(), {
    id,
    title: fields.title ?? id,
    createdAt: new Date(fields.created ?? '2026-01-01T00:00:00Z'),
    updatedAt: new Date(fields.updated ?? '2026-01-01T00:00:00Z'),
    harness: fields.harness,
  });
}

const none = { archived: new Map<string, string>(), pinned: new Set<string>(), keep: () => false };
const ids = (rows: readonly SessionMetaDto[]) => rows.map(row => row.id);

describe('applyRailView', () => {
  it('hands the rows back in their order for the default view', () => {
    const rows = [chat('b'), chat('a'), chat('c')];
    expect(ids(applyRailView(rows, DEFAULT_RAIL_VIEW, none))).toEqual(['b', 'a', 'c']);
  });

  it('leaves archived chats out unless one is kept or the search is on', () => {
    const rows = [chat('a'), chat('b'), chat('c')];
    const archived = new Map([['b', 't'], ['c', 't']]);
    expect(ids(applyRailView(rows, DEFAULT_RAIL_VIEW, { ...none, archived }))).toEqual(['a']);
    expect(ids(applyRailView(rows, DEFAULT_RAIL_VIEW, { ...none, archived, keep: id => id === 'c' }))).toEqual(['a', 'c']);
    expect(ids(applyRailView(rows, DEFAULT_RAIL_VIEW, { ...none, archived, searching: true }))).toEqual(['a', 'b', 'c']);
  });

  it('filters by agent, and keeps the chat that must stay', () => {
    const rows = [chat('n1', { harness: 'native' }), chat('c1'), chat('n2', { harness: 'native' }), chat('o1', { harness: 'opencode' })];
    expect(ids(applyRailView(rows, { sort: 'activity', agent: 'native' }, none))).toEqual(['n1', 'n2']);
    expect(ids(applyRailView(rows, { sort: 'activity', agent: 'other' }, none))).toEqual(['c1', 'o1']);
    expect(ids(applyRailView(rows, { sort: 'activity', agent: 'native' }, { ...none, keep: id => id === 'c1' }))).toEqual(['n1', 'c1', 'n2']);
  });

  it('sorts by creation date, newest first, ties by last activity', () => {
    const rows = [
      chat('old', { created: '2026-01-01T00:00:00Z' }),
      chat('tie-quiet', { created: '2026-03-01T00:00:00Z', updated: '2026-03-01T00:00:00Z' }),
      chat('tie-busy', { created: '2026-03-01T00:00:00Z', updated: '2026-04-01T00:00:00Z' }),
    ];
    expect(ids(applyRailView(rows, { sort: 'created', agent: 'all' }, none))).toEqual(['tie-busy', 'tie-quiet', 'old']);
  });

  it('sorts by title ignoring case, ties by last activity', () => {
    const rows = [
      chat('1', { title: 'beta' }),
      chat('2', { title: 'Alpha', updated: '2026-01-01T00:00:00Z' }),
      chat('3', { title: 'alpha', updated: '2026-02-01T00:00:00Z' }),
    ];
    expect(ids(applyRailView(rows, { sort: 'title', agent: 'all' }, { ...none, locale: 'en' }))).toEqual(['3', '2', '1']);
  });

  it('puts pinned chats first in every order and does not change its input', () => {
    const rows = [chat('a', { title: 'a' }), chat('b', { title: 'b' }), chat('c', { title: 'c' })];
    const snapshot = ids(rows);
    const view: RailView = { sort: 'title', agent: 'all' };
    expect(ids(applyRailView(rows, view, { ...none, pinned: new Set(['c']) }))).toEqual(['c', 'a', 'b']);
    expect(ids(rows)).toEqual(snapshot);
  });
});

describe('newestArchivedFirst', () => {
  it('orders by the time of archiving', () => {
    const archived = new Map([['a', '2026-11-01T00:00:00Z'], ['b', '2026-11-03T00:00:00Z'], ['c', '2026-11-02T00:00:00Z']]);
    expect(newestArchivedFirst([{ id: 'a' }, { id: 'b' }, { id: 'c' }], archived).map(row => row.id)).toEqual(['b', 'c', 'a']);
  });
});

describe('the stored view', () => {
  afterEach(() => {
    vi.restoreAllMocks();
    localStorage.clear();
  });

  it('round-trips a choice', () => {
    writeRailView({ sort: 'title', agent: 'native' });
    expect(readRailView()).toEqual({ sort: 'title', agent: 'native' });
    expect(isCustomRailView(readRailView())).toBe(true);
    expect(isCustomRailView(DEFAULT_RAIL_VIEW)).toBe(false);
  });

  it('reads anything odd as the default, part by part', () => {
    localStorage.setItem('aibridge:shell:rail-view', 'not json');
    expect(readRailView()).toEqual(DEFAULT_RAIL_VIEW);
    localStorage.setItem('aibridge:shell:rail-view', JSON.stringify({ sort: 'sideways', agent: 'other' }));
    expect(readRailView()).toEqual({ sort: 'activity', agent: 'other' });
    localStorage.setItem('aibridge:shell:rail-view', 'null');
    expect(readRailView()).toEqual(DEFAULT_RAIL_VIEW);
  });

  it('survives a storage that throws', () => {
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => { throw new Error('blocked'); });
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => { throw new Error('blocked'); });
    expect(readRailView()).toEqual(DEFAULT_RAIL_VIEW);
    expect(() => writeRailView({ sort: 'title', agent: 'all' })).not.toThrow();
  });
});
