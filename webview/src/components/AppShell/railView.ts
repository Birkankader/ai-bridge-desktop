import type { SessionMetaDto } from '@/dto';
import { pinnedFirst } from './useSessionMarks';

/** How the rail orders the chats of an environment. */
export type RailSort = 'activity' | 'created' | 'title';
/** Which agents' chats the rail shows: all, the built-in agent's, or the others'. */
export type RailAgentFilter = 'all' | 'native' | 'other';

export interface RailView {
  sort: RailSort;
  agent: RailAgentFilter;
}

export const DEFAULT_RAIL_VIEW: RailView = { sort: 'activity', agent: 'all' };

const SORTS: readonly RailSort[] = ['activity', 'created', 'title'];
const AGENTS: readonly RailAgentFilter[] = ['all', 'native', 'other'];

const STORAGE_KEY = 'aibridge:shell:rail-view';

/** Whether the user chose something other than today's order and every agent. */
export function isCustomRailView(view: RailView): boolean {
  return view.sort !== DEFAULT_RAIL_VIEW.sort || view.agent !== DEFAULT_RAIL_VIEW.agent;
}

/**
 * The sort and filter the user last chose. A per-viewer convenience kept in localStorage like the
 * rail's width: anything missing, unreadable or odd means the default.
 */
export function readRailView(): RailView {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return DEFAULT_RAIL_VIEW;
    const parsed = JSON.parse(raw) as Partial<Record<keyof RailView, unknown>> | null;
    return {
      sort: SORTS.find(sort => sort === parsed?.sort) ?? DEFAULT_RAIL_VIEW.sort,
      agent: AGENTS.find(agent => agent === parsed?.agent) ?? DEFAULT_RAIL_VIEW.agent,
    };
  } catch {
    return DEFAULT_RAIL_VIEW;
  }
}

export function writeRailView(view: RailView): void {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(view));
  } catch {
    // ignore (quota exceeded, privacy mode)
  }
}

export interface RailViewContext {
  /** The archived chats (id to the time it was archived). */
  archived: ReadonlyMap<string, string>;
  pinned: ReadonlySet<string>;
  /** A chat that stays in the list whatever the view says: the open one, or one at work. */
  keep: (sessionId: string) => boolean;
  /** The rail search has text: archived chats are searched too. */
  searching?: boolean;
  /** The language titles are compared in. */
  locale?: string;
}

/**
 * The rows of one environment as the rail draws them: archived chats left out (unless kept),
 * the agent filter, the chosen order, and the pinned chats first. The input is not changed; with
 * the default view and nothing archived the rows keep the order they came in.
 */
export function applyRailView(
  sessions: readonly SessionMetaDto[],
  view: RailView,
  { archived, pinned, keep, searching = false, locale }: RailViewContext,
): readonly SessionMetaDto[] {
  let rows = sessions.filter(session => searching || !archived.has(session.id) || keep(session.id));
  if (view.agent !== 'all') {
    rows = rows.filter(session => (session.harness === 'native') === (view.agent === 'native') || keep(session.id));
  }
  if (view.sort === 'created') {
    rows = [...rows].sort((a, b) => b.createdAt.getTime() - a.createdAt.getTime() || b.updatedAt.getTime() - a.updatedAt.getTime());
  } else if (view.sort === 'title') {
    rows = [...rows].sort((a, b) => (
      a.title.localeCompare(b.title, locale, { sensitivity: 'base' }) || b.updatedAt.getTime() - a.updatedAt.getTime()
    ));
  }
  return pinnedFirst(rows, pinned);
}

/** Archived chats of an environment, the most recently archived first. */
export function newestArchivedFirst<T extends { id: string }>(
  sessions: readonly T[],
  archived: ReadonlyMap<string, string>,
): T[] {
  return [...sessions].sort((a, b) => (archived.get(b.id) ?? '').localeCompare(archived.get(a.id) ?? ''));
}
