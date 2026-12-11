/**
 * The office as the core sends it (GET_OFFICE, OFFICE_CHANGED). `people`, `leaderboard`, `shop` and
 * `look` are the office server's own, already masked by it: only the user's own leaderboard row has a
 * name, and the shop's wallet and the look are the user's own.
 */

import { readInteraction, type Interaction } from './room/acts';
import { readChoice, type LookChoice } from './room/look';
import { readRoomPlace, type RoomPlace } from './room/lounge';
import { readArrangement, type DeskArrangement } from './room/places';

export type OfficeState = 'working' | 'idle' | 'offline';

/** What a calendar holds: a meeting, or time out of office. */
export type Busy = 'meeting' | 'outOfOffice';

/** What a person's calendar holds now and when it ends, on the office server's clock. Never what it is. */
export interface CalendarNow {
  busy: Busy;
  until: number;
}

/**
 * What the room says of a person: their state, or while no agent of theirs works, their calendar,
 * whether they use their computer, or their computer going unused.
 */
export type ShownState = OfficeState | Busy | 'active' | 'away';

export interface OfficePerson {
  id: string;
  name: string;
  state: OfficeState;
  /** When the state began; for `offline` when the person was last seen. */
  since?: number;
  you?: boolean;
  /** Per slot, what the person put on their desk from the shop. */
  desk?: Record<string, string>;
  /** What the person chose for their figure; absent while they chose none. */
  look?: LookChoice;
  /** Where the person put the things on their desk, per slot; absent while everything stands in its standard place. */
  arrangement?: DeskArrangement;
  /** The person's own seat in the room as the office server keeps it; absent from a server older than seats. */
  seat?: number;
  /** What the person last asked to do in the room, for 90 seconds; absent from a server older than that. */
  interaction?: Interaction;
  /**
   * While nobody has used the person's computer for a while, or its screen is locked: since when they
   * last used it, on the server's clock. Absent while they are at it, from a server or an app that
   * does not say, and for the user themself, who is looking at the room.
   */
  away?: { since: number };
  /** What the person's calendar holds now; absent while it holds nothing or the person does not share it. */
  calendar?: CalendarNow;
  /**
   * While the person used their computer in the last minutes: their figure types at the keyboard,
   * agent or not. Absent otherwise, and from a server or an app that does not say.
   */
  active?: boolean;
}

/** One thing the office's shop sells, its price in tokens at this server. */
export interface ShopItem {
  id: string;
  slot: string;
  price: number;
  /** `room` for a thing for the office's lounge; absent for a thing for one's desk. */
  area?: 'room';
}

/** One thing someone bought for the office, as the office server keeps it. */
export interface RoomThing {
  /** Its own id, given when it was bought. */
  id: number;
  /** The catalog's id. */
  item: string;
  /** The person id of who bought it: the one person who may move it or put it away. */
  owner: string;
  /** Where it stands in the lounge; null while put away. */
  place: RoomPlace | null;
}

/** The shop as the office server sends it to this user. */
export interface OfficeShop {
  items: ShopItem[];
  wallet: { earned: number; spent: number; balance: number };
  owned: string[];
  /** Per slot, the owned item on the desk. */
  equipped: Record<string, string>;
  /** How many days back tokens go into the wallet. */
  creditDays?: number;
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
  /** Whether a presence says the user is away and what their calendar holds; absent from a core before it. */
  shareStatus?: boolean;
  builtInUrl: string;
  informed: boolean;
  notice: string | null;
  me: { id: string; name: string; state: 'working' | 'idle' };
  status: { phase: OfficePhase; error: string | null; at: number };
  people: OfficePerson[];
  leaderboard: Leaderboard | null;
  /** Null until a server with a shop answers. */
  shop?: OfficeShop | null;
  /** The user's own look as the server keeps it (`{}` while none); null until a server that keeps looks answers. */
  look?: Record<string, unknown> | null;
  /** The user's own arrangement as the server keeps it (`{}` while none); null until a server that keeps arrangements answers. */
  arrangement?: Record<string, unknown> | null;
  /**
   * The things bought for the office: every one standing in the lounge, and the user's own put away;
   * null until a server that keeps them answers.
   */
  roomItems?: unknown[] | null;
  serverNow: number | null;
  /**
   * How far the office server's clock is ahead of this computer's, in milliseconds, as the last
   * presence measured it; null until a server answers. The room runs on the server's clock, so
   * every computer shows the same walk at the same moment.
   */
  clockOffset?: number | null;
  every: number;
  today: { date: string; input: number; output: number };
  /** What the office server said about chat: `unsupported` for a server older than chat. */
  chat?: 'unknown' | 'available' | 'unsupported';
  /**
   * How many lines someone else said in the office's chat while no Office page was in view; 0 once
   * one is. Absent from a core before it.
   */
  chatUnread?: number;
}

/** A count of unread lines as a badge shows it: at most two digits and a plus. */
export function unreadLabel(count: number): string {
  return count > 99 ? '99+' : String(count);
}

/** The unread lines of the office's chat that the view says, 0 when it says none. */
export function chatUnreadOf(view: OfficeView | null): number {
  const count = view?.chatUnread;
  return typeof count === 'number' && Number.isFinite(count) && count > 0 ? Math.floor(count) : 0;
}

const STATES: readonly OfficeState[] = ['working', 'idle', 'offline'];
const BUSY: readonly Busy[] = ['meeting', 'outOfOffice'];

/**
 * What the room says of `person`: working first, then their calendar, then whether they use their
 * computer or it goes unused.
 */
export function shownState(person: OfficePerson): ShownState {
  if (person.state !== 'idle') return person.state;
  if (person.calendar) return person.calendar.busy;
  if (person.active) return 'active';
  return person.away ? 'away' : 'idle';
}

/** How `person`'s figure sits: typing while an agent of theirs works or they use their computer. */
export function poseOf(person: OfficePerson): OfficeState {
  return person.state === 'idle' && person.active ? 'working' : person.state;
}

/**
 * Whether `person` takes no walks: an agent of theirs works, they use their computer, their calendar
 * holds a meeting (a call at the desk) or time off, their chair is empty, or they are asleep.
 */
export function staysSeated(person: OfficePerson): boolean {
  return person.state !== 'idle' || person.active === true || person.calendar !== undefined || person.away !== undefined;
}

/** Whether `person`'s chair stands empty: away from their computer while no agent of theirs works. */
export function awayFromDesk(person: OfficePerson): boolean {
  return person.state === 'idle' && !person.active && person.away !== undefined;
}

function readAway(value: unknown): { since: number } | undefined {
  if (!value || typeof value !== 'object') return undefined;
  const { since } = value as Record<string, unknown>;
  return typeof since === 'number' && Number.isFinite(since) ? { since } : undefined;
}

function readCalendar(value: unknown): CalendarNow | undefined {
  if (!value || typeof value !== 'object') return undefined;
  const { busy, until } = value as Record<string, unknown>;
  return BUSY.includes(busy as Busy) && typeof until === 'number' && Number.isFinite(until)
    ? { busy: busy as Busy, until }
    : undefined;
}

function isNumber(value: unknown): value is number {
  return typeof value === 'number' && Number.isFinite(value);
}

/** A seat the server sent, or undefined when it is not one. */
function seatOf(value: unknown): number | undefined {
  return typeof value === 'number' && Number.isInteger(value) && value >= 0 ? value : undefined;
}

/** The view's clock offset in milliseconds; 0 until a server measured one. */
export function clockOffsetOf(view: OfficeView | null): number {
  const offset = view?.clockOffset;
  return isNumber(offset) ? offset : 0;
}

/** Only the slots whose item is an id: what the room can be asked to draw. */
function deskOf(value: unknown): Record<string, string> | undefined {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return undefined;
  const desk = Object.fromEntries(Object.entries(value).filter(([, id]) => typeof id === 'string' && id !== ''));
  return Object.keys(desk).length > 0 ? desk : undefined;
}

/** The view's shop when it has the shape this page reads, else null (a server without a shop). */
export function readShop(view: OfficeView | null): OfficeShop | null {
  const shop = view?.shop;
  if (!shop || typeof shop !== 'object' || !Array.isArray(shop.items) || !shop.wallet || typeof shop.wallet !== 'object') return null;
  const items = shop.items.filter((item): item is ShopItem =>
    !!item && typeof item.id === 'string' && typeof item.slot === 'string' && isNumber(item.price));
  const wallet = {
    earned: isNumber(shop.wallet.earned) ? shop.wallet.earned : 0,
    spent: isNumber(shop.wallet.spent) ? shop.wallet.spent : 0,
    balance: isNumber(shop.wallet.balance) ? shop.wallet.balance : 0,
  };
  const owned = Array.isArray(shop.owned) ? shop.owned.filter((id): id is string => typeof id === 'string') : [];
  return {
    items,
    wallet,
    owned,
    equipped: deskOf(shop.equipped) ?? {},
    creditDays: isNumber(shop.creditDays) ? shop.creditDays : undefined,
  };
}

/** The things of the office as the server sent them, leaving out any this app cannot read; null from a server without them. */
export function readRoomThings(view: OfficeView | null): RoomThing[] | null {
  const items = view?.roomItems;
  if (!Array.isArray(items)) return null;
  return items.flatMap(value => {
    if (!value || typeof value !== 'object') return [];
    const { id, item, owner, place } = value as Record<string, unknown>;
    if (typeof id !== 'number' || !Number.isInteger(id) || id <= 0 || typeof item !== 'string' || typeof owner !== 'string') return [];
    return [{ id, item, owner, place: readRoomPlace(place) }];
  });
}

/** Whether the office server keeps looks: it answered with one, even an empty one. */
export function keepsLooks(view: OfficeView | null): boolean {
  const look = view?.look;
  return !!look && typeof look === 'object' && !Array.isArray(look);
}

/** Whether the office server keeps arrangements of desks: it answered with one, even an empty one. */
export function keepsArranging(view: OfficeView | null): boolean {
  const arrangement = view?.arrangement;
  return !!arrangement && typeof arrangement === 'object' && !Array.isArray(arrangement);
}

/**
 * The people the room draws: the server's, with the user's own state taken from this app (it is
 * fresher than the server's by up to one presence), and their desk from their shop and their look
 * from the view (each fresher by one presence after a change). With no server answer the user sits
 * alone.
 */
export function roomPeople(view: OfficeView | null): OfficePerson[] {
  if (!view) return [];
  const listed = Array.isArray(view.people)
    ? view.people.filter(p => p && typeof p.id === 'string' && p.id !== '' && typeof p.name === 'string')
      .map(p => ({
        ...p,
        state: STATES.includes(p.state) ? p.state : 'offline' as OfficeState,
        desk: deskOf(p.desk),
        look: readChoice(p.look) ?? undefined,
        arrangement: readArrangement(p.arrangement),
        seat: seatOf(p.seat),
        interaction: readInteraction(p.interaction) ?? undefined,
        away: readAway(p.away),
        calendar: readCalendar(p.calendar),
        active: p.active === true || undefined,
      }))
    : [];
  const meState: OfficeState = view.enabled ? view.me.state : 'idle';
  // The user is looking at the room, so at their computer, as everyone else sees while they share it.
  const meActive = view.shareStatus === true || undefined;
  const shop = readShop(view);
  const look = keepsLooks(view) ? readChoice(view.look) ?? undefined : undefined;
  const arrangement = keepsArranging(view) ? readArrangement(view.arrangement) : undefined;
  let found = false;
  const people = listed.map(person => {
    if (person.you || person.id === view.me.id) {
      found = true;
      return {
        ...person,
        you: true,
        state: meState,
        // The server's `since` is of the state it last heard; of this app's own newer one it says nothing.
        since: meState === person.state ? person.since : undefined,
        desk: shop ? deskOf(shop.equipped) : person.desk,
        look: keepsLooks(view) ? look : person.look,
        arrangement: keepsArranging(view) ? arrangement : person.arrangement,
        // The user is looking at the room, so not away, whatever the last presence said.
        away: undefined,
        active: meActive ?? person.active,
      };
    }
    return person;
  });
  if (!found && view.me.id) {
    people.push({ id: view.me.id, name: view.me.name, state: meState, you: true, desk: shop ? deskOf(shop.equipped) : undefined, look, arrangement, seat: undefined, interaction: undefined, away: undefined, calendar: undefined, active: meActive });
  }
  return people;
}

/** The people with the user's own figure in the look being edited. */
export function withLook(people: OfficePerson[], look: LookChoice | null): OfficePerson[] {
  if (!look) return people;
  return people.map(person => (person.you ? { ...person, look } : person));
}

/** The people with the user's own desk arranged as given (an empty one is the standard places). */
export function withArrangement(people: OfficePerson[], arrangement: DeskArrangement | null): OfficePerson[] {
  if (!arrangement) return people;
  const places = Object.keys(arrangement).length > 0 ? arrangement : undefined;
  return people.map(person => (person.you ? { ...person, arrangement: places } : person));
}

/** The people with one item tried on the user's own desk, as the shop previews it. */
export function withPreview(people: OfficePerson[], preview: ShopItem | null): OfficePerson[] {
  if (!preview) return people;
  return people.map(person => (person.you ? { ...person, desk: { ...person.desk, [preview.slot]: preview.id } } : person));
}

/**
 * How many people work, use their computer, sit at their desk, are away from it and sleep: `active`
 * is the ones typing with no agent working, `away` the empty chairs.
 */
export function stateCounts(people: readonly OfficePerson[]): Record<OfficeState | 'active' | 'away', number> {
  const counts: Record<OfficeState | 'active' | 'away', number> = { working: 0, active: 0, idle: 0, away: 0, offline: 0 };
  for (const person of people) {
    const key = awayFromDesk(person) ? 'away' : person.state === 'idle' && person.active ? 'active' : person.state;
    counts[key] += 1;
  }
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
