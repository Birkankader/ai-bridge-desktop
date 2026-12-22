import { awayFromDesk, type OfficePerson, type OfficeView } from '../officeTypes';
import type { Side } from './sim';

/**
 * The office's foosball table as the office server sends it: the price of a game, the user's coins (the
 * music box's own), who gets a share of what is played, the matches under way and the week's winners.
 * The game itself is played on the players' computers (./sim); the server only carries it from one to
 * the other. Pure, so it is tested without a page.
 */

/** The shop's id of the table. */
export const FOOSBALL_ITEM = 'fun.foosball';
/** How long an invitation waits for its answer, in milliseconds: the office server's own number. */
export const INVITE_MS = 60_000;

export type Stage = 'invited' | 'playing' | 'over';

export interface FoosballMatch {
  id: number;
  /** The thing of the office it is played on. */
  table: number;
  /** Who started it: they run the game and attack to the right. */
  by: string;
  /** Whom they play; null for the computer. */
  to: string | null;
  stage: Stage;
  /** When it reached that stage, in milliseconds on the server's clock. */
  since: number;
  score: [number, number];
  /** How it ended: `played`, `left`, `declined`, `cancelled` or `expired`. */
  end: string | null;
  winner: string | null;
}

export interface Foosball {
  /** Tokens for one coin; one coin plays one game. */
  coinPrice: number;
  coins: number;
  /** Who gets a share of every coin played, and its percent; null when nobody does. */
  keeper: string | null;
  share: number;
  matches: FoosballMatch[];
  /** The most wins against people in the last seven days. */
  wins: { id: string; wins: number }[];
}

function isCount(value: unknown): value is number {
  return typeof value === 'number' && Number.isInteger(value) && value >= 0;
}

const text = (value: unknown): string | null => (typeof value === 'string' && value !== '' ? value : null);

/** One match as the server sent it; null for what this version cannot read. */
export function readMatch(value: unknown): FoosballMatch | null {
  if (!value || typeof value !== 'object') return null;
  const { id, table, by, to, stage, since, score, end, winner } = value as Record<string, unknown>;
  if (!isCount(id) || !isCount(table) || typeof by !== 'string' || !isCount(since)) return null;
  if (stage !== 'invited' && stage !== 'playing' && stage !== 'over') return null;
  if (!Array.isArray(score) || !isCount(score[0]) || !isCount(score[1])) return null;
  return { id, table, by, to: text(to), stage, since, score: [score[0], score[1]], end: text(end), winner: text(winner) };
}

/** The view's foosball; null from an office server without it, or with its table closed. */
export function readFoosball(view: OfficeView | null): Foosball | null {
  const value = view?.foosball;
  if (!value || typeof value !== 'object') return null;
  const { coinPrice, coins, keeper, share, matches, wins } = value as Record<string, unknown>;
  if (!isCount(coinPrice) || !isCount(coins)) return null;
  return {
    coinPrice,
    coins,
    keeper: isCount(share) && share > 0 ? text(keeper) : null,
    share: isCount(share) ? share : 0,
    matches: Array.isArray(matches) ? matches.flatMap(match => readMatch(match) ?? []) : [],
    wins: Array.isArray(wins)
      ? wins.flatMap(row => (row && typeof row.id === 'string' && isCount(row.wins) ? [{ id: row.id as string, wins: row.wins as number }] : []))
      : [],
  };
}

/** The side of the table `person` plays on; null for someone who watches. */
export function sideOf(match: FoosballMatch, person: string | null): Side | null {
  return person === null ? null : match.by === person ? 0 : match.to === person ? 1 : null;
}

/** The match on the table `table`, or the invitation to one. */
export function matchAt(foosball: Foosball | null, table: number): FoosballMatch | null {
  return foosball?.matches.find(match => match.table === table && match.stage !== 'over') ?? null;
}

/** The invitation that waits for the answer of `me`. */
export function invitationFor(foosball: Foosball | null, me: string | null): FoosballMatch | null {
  return foosball?.matches.find(match => match.stage === 'invited' && match.to !== null && match.to === me) ?? null;
}

export type InviteBlock = 'notHere' | 'plays';

/** Why `person` cannot be called to a game now, from what the view shows; null when nothing stands in the way. */
export function inviteBlock(foosball: Foosball, person: OfficePerson): InviteBlock | null {
  if (person.state === 'offline' || awayFromDesk(person)) return 'notHere';
  return foosball.matches.some(match => match.stage !== 'over' && sideOf(match, person.id) !== null) ? 'plays' : null;
}
