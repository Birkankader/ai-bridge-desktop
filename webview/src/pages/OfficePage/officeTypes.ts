/**
 * The office as the core sends it (GET_OFFICE, OFFICE_CHANGED). `people` and `leaderboard` are the
 * office server's own, already masked by it: only the user's own leaderboard row has a name.
 */

export type OfficeState = 'working' | 'idle' | 'offline';

export interface OfficePerson {
  id: string;
  name: string;
  state: OfficeState;
  /** When the state began; for `offline` when the person was last seen. */
  since?: number;
  you?: boolean;
}

export type LeaderboardPeriod = 'day' | 'week' | 'month';

export interface LeaderboardRow {
  rank: number;
  tokens: number;
  /** Only on the user's own row. */
  you?: boolean;
  name?: string;
}

export interface Leaderboard {
  /** The last whole day the board counts, `YYYY-MM-DD`. */
  asOf: string;
  computedAt?: number;
  periods: Partial<Record<LeaderboardPeriod, LeaderboardRow[]>>;
}

export type OfficePhase = 'off' | 'noServer' | 'connecting' | 'connected' | 'unreachable';

export interface OfficeView {
  enabled: boolean;
  url: string;
  customUrl: string | null;
  builtInUrl: string;
  informed: boolean;
  notice: string | null;
  me: { id: string; name: string; state: 'working' | 'idle' };
  status: { phase: OfficePhase; error: string | null; at: number };
  people: OfficePerson[];
  leaderboard: Leaderboard | null;
  serverNow: number | null;
  every: number;
  today: { date: string; input: number; output: number };
}

const STATES: readonly OfficeState[] = ['working', 'idle', 'offline'];

/**
 * The people the room draws: the server's, with the user's own state taken from this app (it is
 * fresher than the server's by up to one presence). With no server answer the user sits alone.
 */
export function roomPeople(view: OfficeView | null): OfficePerson[] {
  if (!view) return [];
  const listed = Array.isArray(view.people)
    ? view.people.filter(p => p && typeof p.id === 'string' && p.id !== '' && typeof p.name === 'string')
      .map(p => ({ ...p, state: STATES.includes(p.state) ? p.state : 'offline' as OfficeState }))
    : [];
  const meState: OfficeState = view.enabled ? view.me.state : 'idle';
  let found = false;
  const people = listed.map(person => {
    if (person.you || person.id === view.me.id) {
      found = true;
      return { ...person, you: true, state: meState };
    }
    return person;
  });
  if (!found && view.me.id) {
    people.push({ id: view.me.id, name: view.me.name, state: meState, you: true });
  }
  return people;
}

/** How many are working, idle and asleep. */
export function stateCounts(people: readonly OfficePerson[]): Record<OfficeState, number> {
  const counts: Record<OfficeState, number> = { working: 0, idle: 0, offline: 0 };
  for (const person of people) counts[person.state] += 1;
  return counts;
}

/** A token count as people say it: 950, 12.4K, 3.1M. */
export function formatTokens(tokens: number, locale?: string): string {
  const format = (value: number, digits: number) =>
    new Intl.NumberFormat(locale, { maximumFractionDigits: digits, minimumFractionDigits: 0 }).format(value);
  if (tokens >= 1_000_000_000) return `${format(tokens / 1_000_000_000, 1)}B`;
  if (tokens >= 1_000_000) return `${format(tokens / 1_000_000, 1)}M`;
  if (tokens >= 1_000) return `${format(tokens / 1_000, 1)}K`;
  return format(tokens, 0);
}
