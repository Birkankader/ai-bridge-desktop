/**
 * The office as the core sends it (GET_OFFICE, OFFICE_CHANGED). `people`, `leaderboard`, `shop` and
 * `look` are the office server's own, already masked by it: only the user's own leaderboard row has a
 * name, and the shop's wallet and the look are the user's own.
 */

import { readInteraction, type Interaction } from './room/acts';
import { giftEnd, isGiftItem, readGifts, type OfficeGift } from './room/gifts';
import { readChoice, type LookChoice } from './room/look';
import { readRoomPlace, type RoomPlace } from './room/lounge';
import { readMusic, type MusicBox } from './room/music';
import type { DeskSpot } from './room/deskSpots';
import { inColor } from './room/itemColors';
import { readArrangement, type DeskArrangement } from './room/places';
import { readBowls, type Bowls } from './room/bowls';
import { readSnowmen, type Snowman } from './room/snowman';
import { isWearSlot, putOn, readWear, type Wear } from './room/wear';
import { readBoard, type Board } from './room/whiteboard';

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
  /** An office admin: the room marks their name with a crown. Absent for everyone else, and from a server before admins. */
  admin?: boolean;
  /** Per slot (`top`, `scarf`, `hat`), what the person wears from the shop; absent while nothing. */
  wear?: Wear;
}

/** One thing the office's shop sells, its price in tokens at this server. */
export interface ShopItem {
  id: string;
  slot: string;
  /** What it costs this moment, with the best discount of the campaigns that run taken off. */
  price: number;
  /** What it costs without a campaign; only while a campaign makes it cheaper. */
  was?: number;
  /** The season it is made for; absent for a thing of all year. */
  season?: OfficeTheme;
  /**
   * `room` for a thing for the office, `wear` for clothes for one's figure, `gift` for something to send
   * someone; absent for a thing for one's desk.
   */
  area?: 'room' | 'wear' | 'gift';
  /** Of a gift, the seconds it lasts on the recipient's desk while they drink or eat it. */
  lasts?: number;
  /**
   * `admin` for a thing the office server sells only to an office admin, and lists only for one; `given` for one
   * nobody can buy, which the office's admin gives and the server lists only for who has it. Absent for everyone's.
   */
  only?: 'admin' | 'given';
  /** The colours it may be shown in, changed for nothing, the first its own look; absent for a thing of one look. */
  colors?: string[];
}

/** Something a campaign gives for nothing, once a person. */
export interface CampaignFreebie {
  /** The catalog's id, or `coin` for a coin of the music box. */
  item: string;
  /** The tokens to spend in the campaign to get it; 0 for everyone who is in the office while it runs. */
  at: number;
  /** The user has it already. */
  got: boolean;
}

/** A campaign that runs now, as the office's admin made it. */
export interface Campaign {
  id: number;
  name: string;
  /** Its last day, `YYYY-MM-DD`; absent while it has none. */
  until?: string;
  /** What it takes off the price of the things in it, in percent; 0 when it only gives things. */
  percent: number;
  /** The tokens the user spent while it ran. */
  spent: number;
  freebies: CampaignFreebie[];
}

/**
 * What the office server says of the user's earning: how much of today counted, and what keeps
 * tokens from counting. Absent from a server before it.
 */
export interface FairPlay {
  /** The user's tokens of the server's today that counted. */
  today: number;
  /** The most tokens of one day that count; absent while there is no ceiling. */
  dailyCap?: number;
  /** An office admin stopped this person's earning. */
  frozen?: boolean;
  /** This app is older than the office asks for: its tokens do not count until it is updated. */
  updateNeeded?: boolean;
  /**
   * The office's admin lets what the agent uses while nobody is at the computer count. Absent while
   * the app leaves those tokens out.
   */
  countsUnattended?: boolean;
}

/** One thing someone bought for the office, as the office server keeps it. */
export interface RoomThing {
  /** Its own id, given when it was bought. */
  id: number;
  /** The catalog's id. */
  item: string;
  /**
   * The person id of who bought it: the one person who may put it away, and move it while the office
   * does not let everyone carry its things (`RoamView.carry`).
   */
  owner: string;
  /** Where it stands, in the lounge or among the desks; null while put away. */
  place: RoomPlace | null;
  /** A lamp or a fire someone turned off; absent while it is lit, and from a server before that. */
  off?: boolean;
}

/** The shop as the office server sends it to this user. */
export interface OfficeShop {
  items: ShopItem[];
  /** `received`: what came with gifts from others, absent from a server where a gift gives nothing. */
  wallet: { earned: number; spent: number; balance: number; received?: number };
  owned: string[];
  /** Per slot, the owned item on the desk or worn; a second thing of a kind and more in copies of a slot (`plant.2`). */
  equipped: Record<string, string>;
  /**
   * Per item, how many more than the first of it the user has, for a desk with more than one;
   * absent from an office server that keeps one of each.
   */
  copies?: Record<string, number>;
  /** How many days back tokens go into the wallet. */
  creditDays?: number;
  /** The user is an office admin: the shop lists the admin's own things and the figure may wear the crown and cape. */
  admin?: boolean;
  /** What the server says of the user's earning; absent from a server before it. */
  fairPlay?: FairPlay;
  /** The campaigns that run now; absent while none does, and from a server before them. */
  campaigns?: Campaign[];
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

/** The season the office server dresses the room for: snow, hats and a tree at New Year. */
export type OfficeTheme = 'newyear';

/** Someone who visits the office on the days the server sets, walking the aisles; not a person of the office. */
export interface OfficeVisitor {
  name: string;
  /** When the visit began and when it ends, on the office server's clock. */
  since: number;
  until: number;
  /** They say something once in this many minutes: 0 never, 1 at every desk they stop at. */
  talkMinutes: number;
}

/** How often a visitor speaks when the office server is from before it said so. */
export const VISITOR_TALK_MINUTES = 10;

export type OfficePhase = 'off' | 'noServer' | 'connecting' | 'connected' | 'unreachable' | 'banned';

export interface OfficeView {
  enabled: boolean;
  url: string;
  customUrl: string | null;
  /** Whether a presence says the user is away and what their calendar holds; absent from a core before it. */
  shareStatus?: boolean;
  builtInUrl: string;
  /** When the organization's settings came from the office's server; null without any, absent from a core before them. */
  organizationAt?: number | null;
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
  /** The season the office server dresses the room for; null or absent while none, and from a core or server before themes. */
  theme?: unknown;
  /** The office's visitor while visiting; null or absent otherwise, and from a core or server before visitors. */
  visitor?: unknown;
  /**
   * The gifts under way (`{ id, item, from, to, start, lasts }`), as the office server sent them; null
   * or absent from a server without gifts, or one whose admin turned them off.
   */
  gifts?: unknown;
  /**
   * The office's music box (`{ coinPrice, coins, songs, plays }`), as the office server sent it; null
   * or absent from a server without one, or one whose admin turned it off.
   */
  music?: unknown;
  /**
   * The office's foosball table (`{ coinPrice, coins, keeper?, share?, matches, wins }`), as the office
   * server sent it; null or absent from a server without it, or one whose admin closed the table.
   */
  foosball?: unknown;
  /**
   * The snowmen people built (`{ id, x, z, balls, parts, by, at }`), as the office server keeps them
   * while the office is dressed for New Year; null or absent otherwise, and from a server before snowmen.
   */
  snowmen?: unknown;
  /** The bowls of the office's cats (`[{ id, lasts, at, by }]`); null or absent from an office server before them. */
  bowls?: unknown;
  /** The whiteboards' notes and rules (`{ maxChars, maxNotes, maxEach, days, notes }`); null or absent when nobody can write. */
  board?: unknown;
  /**
   * Who walks freely in the office and whether everyone may carry its things (`{ roamers, carry }`), as
   * the office server sent it; null or absent from a server before it.
   */
  roam?: unknown;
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
  /**
   * How many lines of the office's chat tagged the user and were not read; 0 once a window that has
   * the focus shows the recent lines, or the user says something. Absent from a core before it.
   */
  chatMentions?: number;
}

/** A count of unread lines as a badge shows it: at most two digits and a plus. */
export function unreadLabel(count: number): string {
  return count > 99 ? '99+' : String(count);
}

/** The unread lines of the office's chat that the view says, 0 when it says none. */
export function chatUnreadOf(view: OfficeView | null): number {
  return countOf(view?.chatUnread);
}

/** The unread lines that tagged the user, 0 when the view says none. */
export function chatMentionsOf(view: OfficeView | null): number {
  return countOf(view?.chatMentions);
}

/** A count of lines that tagged the user as a badge shows it. */
export function mentionLabel(count: number): string {
  return `@${unreadLabel(count)}`;
}

function countOf(count: unknown): number {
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

/** What the server says of the user's earning, when it says it in a shape this page reads. */
function readFairPlay(value: unknown): FairPlay | undefined {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return undefined;
  const { today, dailyCap, frozen, updateNeeded, countsUnattended } = value as Record<string, unknown>;
  return {
    today: isNumber(today) && today > 0 ? today : 0,
    dailyCap: isNumber(dailyCap) && dailyCap > 0 ? dailyCap : undefined,
    frozen: frozen === true || undefined,
    updateNeeded: updateNeeded === true || undefined,
    countsUnattended: countsUnattended === true || undefined,
  };
}

/** The season the room is dressed for, when the view names one this version draws. */
export function readTheme(view: OfficeView | null): OfficeTheme | null {
  return view?.theme === 'newyear' ? 'newyear' : null;
}

/** The office's visitor while the view says one is here, with a name to show; else null. */
export function readVisitor(view: OfficeView | null): OfficeVisitor | null {
  const value = view?.visitor;
  if (!value || typeof value !== 'object' || Array.isArray(value)) return null;
  const { name, since, until, talkMinutes } = value as Record<string, unknown>;
  if (typeof name !== 'string' || name.trim() === '' || !isNumber(since) || !isNumber(until) || until <= since) return null;
  return { name: name.trim().slice(0, 40), since, until, talkMinutes: isNumber(talkMinutes) && talkMinutes >= 0 ? Math.floor(talkMinutes) : VISITOR_TALK_MINUTES };
}

/** The gifts under way as the view has them; null from a server without gifts, or with them turned off. */
export function readViewGifts(view: OfficeView | null): OfficeGift[] | null {
  return readGifts(view?.gifts);
}

/** The office's music box as the view has it; null from a server without one, or with it turned off. */
export function readViewMusic(view: OfficeView | null): MusicBox | null {
  return readMusic(view?.music);
}

/** The view's snowmen as this version draws them; null while the office server keeps none. */
export function readViewSnowmen(view: OfficeView | null): Snowman[] | null {
  return readSnowmen(view?.snowmen);
}

/** The cats' bowls; null from an office server that keeps none. */
export function readViewBowls(view: OfficeView | null): Bowls | null {
  return readBowls(view?.bowls);
}

/** What is written on the office's whiteboards; null while nobody can write on them. */
export function readViewBoard(view: OfficeView | null): Board | null {
  return readBoard(view?.board);
}

/** The gifts the shop sells that this version can draw, drinks first, then by price. */
export function giftsForSale(shop: OfficeShop | null): ShopItem[] {
  if (!shop) return [];
  const rank = (item: ShopItem) => (item.slot === 'drink' ? 0 : 1);
  return shop.items
    .filter(item => item.area === 'gift' && isGiftItem(item.id) && item.lasts !== undefined)
    .sort((a, b) => rank(a) - rank(b) || a.price - b.price || a.id.localeCompare(b.id));
}

/** What keeps the user from sending one more gift to a person, as the office server would decide it. */
export type GiftBlock = 'self' | 'notHere' | 'pending' | 'full';

/** How many unfinished gifts one desk takes: the office server's own number. */
export const GIFT_QUEUE = 3;

/**
 * Why the user (`me`) cannot send `to` a gift now, from what the view shows; null when nothing in it
 * stands in the way (the office server still has the last word: the price, the limits).
 */
export function giftBlock(me: string | null, to: OfficePerson, gifts: readonly OfficeGift[], now: number): GiftBlock | null {
  if (me !== null && to.id === me) return 'self';
  if (to.state === 'offline' || awayFromDesk(to)) return 'notHere';
  const open = gifts.filter(gift => gift.to === to.id && giftEnd(gift) > now);
  if (me !== null && open.some(gift => gift.from === me)) return 'pending';
  if (open.length >= GIFT_QUEUE) return 'full';
  return null;
}

/** Of what is equipped, the slots of the desk only. */
export function deskPart(equipped: Record<string, string>): Record<string, string> | undefined {
  return deskOf(Object.fromEntries(Object.entries(equipped).filter(([slot]) => !isWearSlot(slot))));
}

/** Of what is equipped, what is worn: the clothes this version can draw. */
export function wearOf(equipped: Record<string, string> | undefined): Wear | undefined {
  return equipped ? readWear(Object.fromEntries(Object.entries(equipped).filter(([slot]) => isWearSlot(slot)))) : undefined;
}

/** The counts of copies the server sent, the ones it can read; undefined from a server that sends none. */
function readCopies(value: unknown): Record<string, number> | undefined {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return undefined;
  return Object.fromEntries(Object.entries(value).filter((entry): entry is [string, number] =>
    isNumber(entry[1]) && Number.isInteger(entry[1]) && entry[1] > 0));
}

/** The campaigns the server sent, the ones it can read; undefined for none. */
function readCampaigns(value: unknown): Campaign[] | undefined {
  if (!Array.isArray(value)) return undefined;
  const campaigns = value.flatMap((entry): Campaign[] => {
    if (!entry || typeof entry !== 'object') return [];
    const { id, name, until, percent, spent, freebies } = entry as Record<string, unknown>;
    if (!isNumber(id) || typeof name !== 'string' || name.trim() === '') return [];
    return [{
      id,
      name: name.trim(),
      until: typeof until === 'string' && /^\d{4}-\d{2}-\d{2}$/.test(until) ? until : undefined,
      percent: isNumber(percent) && percent > 0 ? percent : 0,
      spent: isNumber(spent) && spent > 0 ? spent : 0,
      freebies: (Array.isArray(freebies) ? freebies : []).flatMap((freebie: unknown): CampaignFreebie[] => {
        if (!freebie || typeof freebie !== 'object') return [];
        const { item, at, got } = freebie as Record<string, unknown>;
        return typeof item === 'string' && isNumber(at) ? [{ item, at, got: got === true }] : [];
      }),
    }];
  });
  return campaigns.length > 0 ? campaigns : undefined;
}

/** How much less a thing costs now, in whole percent; null while no campaign makes it cheaper. */
export function discountOf(item: Pick<ShopItem, 'price' | 'was'>): number | null {
  if (item.was === undefined || item.was <= item.price) return null;
  return Math.max(1, Math.round((1 - item.price / item.was) * 100));
}

/** The view's shop when it has the shape this page reads, else null (a server without a shop). */
export function readShop(view: OfficeView | null): OfficeShop | null {
  const shop = view?.shop;
  if (!shop || typeof shop !== 'object' || !Array.isArray(shop.items) || !shop.wallet || typeof shop.wallet !== 'object') return null;
  const items = shop.items.filter((item): item is ShopItem =>
    !!item && typeof item.id === 'string' && typeof item.slot === 'string' && isNumber(item.price))
    // A mark this version does not know says nothing: the server lists only what this user may buy.
    .map(item => ({
      ...item,
      area: item.area === 'room' || item.area === 'wear' || item.area === 'gift' ? item.area : undefined,
      lasts: isNumber(item.lasts) && item.lasts > 0 ? item.lasts : undefined,
      only: item.only === 'admin' || item.only === 'given' ? item.only : undefined,
      was: isNumber(item.was) && item.was > item.price ? item.was : undefined,
      season: item.season === 'newyear' ? 'newyear' as const : undefined,
      colors: Array.isArray(item.colors) ? item.colors.filter(color => typeof color === 'string') : undefined,
    }));
  const wallet = {
    earned: isNumber(shop.wallet.earned) ? shop.wallet.earned : 0,
    spent: isNumber(shop.wallet.spent) ? shop.wallet.spent : 0,
    balance: isNumber(shop.wallet.balance) ? shop.wallet.balance : 0,
    ...(isNumber(shop.wallet.received) && shop.wallet.received >= 0 ? { received: shop.wallet.received } : {}),
  };
  const owned = Array.isArray(shop.owned) ? shop.owned.filter((id): id is string => typeof id === 'string') : [];
  return {
    items,
    wallet,
    owned,
    equipped: deskOf(shop.equipped) ?? {},
    copies: readCopies(shop.copies),
    creditDays: isNumber(shop.creditDays) ? shop.creditDays : undefined,
    admin: shop.admin === true || undefined,
    fairPlay: readFairPlay(shop.fairPlay),
    campaigns: readCampaigns(shop.campaigns),
  };
}

/** The things of the office as the server sent them, leaving out any this app cannot read; null from a server without them. */
export function readRoomThings(view: OfficeView | null): RoomThing[] | null {
  const items = view?.roomItems;
  if (!Array.isArray(items)) return null;
  return items.flatMap(value => {
    if (!value || typeof value !== 'object') return [];
    const { id, item, owner, place, off } = value as Record<string, unknown>;
    if (typeof id !== 'number' || !Number.isInteger(id) || id <= 0 || typeof item !== 'string' || typeof owner !== 'string') return [];
    return [{ id, item, owner, place: readRoomPlace(place), ...(off === true ? { off: true } : {}) }];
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
        wear: readWear(p.wear),
        look: readChoice(p.look) ?? undefined,
        arrangement: readArrangement(p.arrangement),
        seat: seatOf(p.seat),
        interaction: readInteraction(p.interaction) ?? undefined,
        away: readAway(p.away),
        calendar: readCalendar(p.calendar),
        active: p.active === true || undefined,
        admin: p.admin === true || undefined,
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
        desk: shop ? deskPart(shop.equipped) : person.desk,
        wear: shop ? wearOf(shop.equipped) : person.wear,
        look: keepsLooks(view) ? look : person.look,
        arrangement: keepsArranging(view) ? arrangement : person.arrangement,
        // The user is looking at the room, so not away, whatever the last presence said.
        away: undefined,
        active: meActive ?? person.active,
        // The shop is the user's own and a presence fresher.
        admin: (shop ? shop.admin : person.admin) === true || undefined,
      };
    }
    return person;
  });
  if (!found && view.me.id) {
    people.push({ id: view.me.id, name: view.me.name, state: meState, you: true, desk: shop ? deskPart(shop.equipped) : undefined, wear: wearOf(shop?.equipped), look, arrangement, seat: undefined, interaction: undefined, away: undefined, calendar: undefined, active: meActive, admin: shop?.admin === true || undefined });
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

/**
 * The people with one item tried on the user's own desk, or on their figure for clothes, as the shop
 * previews it: on the desk where it would go (`spot`: its slot, or a copy of it at a free place), in
 * its slot when not given, and in `color` when it comes in colours.
 */
export function withPreview(people: OfficePerson[], preview: ShopItem | null, spot?: DeskSpot | null, color?: string | null): OfficePerson[] {
  if (!preview) return people;
  if (preview.area === 'wear') {
    const { slot, id } = preview;
    return isWearSlot(slot) ? people.map(person => (person.you ? { ...person, wear: putOn(person.wear, slot, id) } : person)) : people;
  }
  const key = spot?.slot ?? preview.slot;
  const place = spot?.place;
  return people.map(person => (person.you
    ? { ...person, desk: { ...person.desk, [key]: inColor(preview.id, color) }, arrangement: place ? { ...person.arrangement, [key]: place } : person.arrangement }
    : person));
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
