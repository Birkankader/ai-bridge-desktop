import type { FoosballMatch } from './foosball';
import { openLink, PLAY_EVERY, type Send } from './link';
import { Opponent, type Level } from './opponent';
import {
  advance, clamp, correct, hostInput, newGame, readFrame, readInput, REST, winnerOf, writeFrame, writeInput, WIN, RODS,
  type Game, type Input, type Side,
} from './sim';

/** How long the other side may be silent before the game waits for it, in milliseconds. */
export const SILENT_MS = 2500;
/** How fast the guest's picture closes on what the host said, and how far off it may glide instead of jump. */
const CLOSE_RATE = 14;
const GLIDE_MOST = 0.25;

/** What the page shows beside the table; a new object only when something of it changed. */
export interface RunnerState {
  phase: Game['phase'];
  score: [number, number];
  /** Whose goal the last one was. */
  scorer: Side | null;
  /** The other player is not heard yet, or not any more: the game stands. */
  waiting: boolean;
  /** Once over: how it ended (`played`, `left`, `gone`) and the side that won, if one did. */
  end: string | null;
  winner: Side | null;
}

interface Options {
  match: FoosballMatch;
  side: Side;
  /** How well the computer plays; a match against a person has none. */
  level: Level | null;
  send: Send;
  onState: (state: RunnerState) => void;
  random?: () => number;
  now?: () => number;
}

/**
 * One match as this computer plays it. The one who started it runs the game and tells the other side
 * where everything is; the other tells what their hand does, and moves a copy of the game on between two
 * frames, so their own rods answer at once. Against the computer the frames go out all the same, for the
 * people who watch the table in the room.
 */
export class MatchRunner {
  /** What to draw: the game, with the ball where the picture has it. */
  readonly shown = { x: 0, z: 0 };
  game: Game = newGame();
  paused = false;
  private readonly side: Side;
  private readonly other: Side;
  private readonly solo: boolean;
  private readonly computer: Opponent | null;
  private readonly random: () => number;
  private readonly now: () => number;
  private readonly mine: Input = { ...REST };
  private theirs: Input = REST;
  /** When the other side was last heard, and for the guest the time of the game then. */
  private heard: number | null = null;
  private hostTime = -1;
  private glide = { x: 0, z: 0 };
  private state: RunnerState;
  private readonly close: () => void;

  constructor(private readonly options: Options) {
    this.side = options.side;
    this.other = options.side === 0 ? 1 : 0;
    this.solo = options.match.to === null;
    this.random = options.random ?? Math.random;
    this.now = options.now ?? Date.now;
    this.computer = this.solo ? new Opponent(options.level ?? 'normal', 1, this.random) : null;
    // A page that was loaded again goes on with the score the server has.
    this.game.score = [...options.match.score];
    this.state = { phase: this.game.phase, score: [...this.game.score], scorer: null, waiting: !this.solo, end: null, winner: null };
    this.close = openLink({
      send: options.send,
      match: options.match.id,
      every: PLAY_EVERY,
      say: () => this.say(),
      onFrame: frame => this.hear(frame),
      onMatch: match => { if (match.stage === 'over') this.finish(match.end ?? 'played', match); },
      onGone: () => this.finish('gone', null),
    });
  }

  /** Where the hand holds the rods, -1 to 1 along z. */
  slide(to: number): void {
    this.mine.slide = clamp(to, -1, 1);
  }

  get held(): boolean {
    return this.mine.held;
  }

  get slid(): number {
    return this.mine.slide;
  }

  press(): void {
    this.mine.held = true;
  }

  release(): void {
    if (!this.mine.held) return;
    this.mine.held = false;
    this.mine.kicks += 1;
  }

  /** The button let go without a kick: the window lost the focus, or the game was left for its menu. */
  relax(): void {
    this.mine.held = false;
  }

  /** The game `seconds` on. */
  tick(seconds: number): void {
    if (this.state.end === null && !this.paused) {
      const waiting = !this.solo && (this.heard === null || this.now() - this.heard > SILENT_MS);
      if (!waiting) {
        const theirs = this.computer?.play(this.game, seconds) ?? this.theirs;
        const inputs: [Input, Input] = this.side === 0 ? [this.mine, theirs] : [theirs, this.mine];
        advance(this.game, inputs, seconds, this.random, this.side === 0);
      }
      this.tell({ waiting });
    }
    const closer = Math.exp(-CLOSE_RATE * seconds);
    this.glide.x *= closer;
    this.glide.z *= closer;
    this.shown.x = this.game.ball.x + this.glide.x;
    this.shown.z = this.game.ball.z + this.glide.z;
  }

  stop(): void {
    this.close();
  }

  private say(): Record<string, unknown> {
    if (this.side === 1) return { frame: writeInput(this.mine) };
    return {
      frame: writeFrame(this.game, this.mine),
      score: this.game.score,
      ...(this.game.phase === 'over' ? { over: true } : {}),
    };
  }

  private hear(frame: number[]): void {
    if (this.side === 0) {
      this.theirs = readInput(frame);
      this.heard = this.now();
      return;
    }
    const host = readFrame(frame);
    if (!host) return;
    // A host whose page is hidden says the same moment over and over: that is not playing.
    if (host.time !== this.hostTime || host.phase === 'over') this.heard = this.now();
    this.hostTime = host.time;
    this.theirs = hostInput(frame);
    const before = { ...this.shown };
    this.game = correct(this.game, host, this.side, this.theirs.kicks);
    const x = before.x - host.ball.x;
    const z = before.z - host.ball.z;
    this.glide = Math.hypot(x, z) <= GLIDE_MOST ? { x, z } : { x: 0, z: 0 };
  }

  private finish(end: string, match: FoosballMatch | null): void {
    const winner = match?.winner
      ? (match.winner === this.options.match.by ? 0 : 1)
      : end === 'played' ? winnerOf({ phase: 'over', score: match?.score ?? this.game.score }) : null;
    if (match) this.game.score = [...match.score];
    this.tell({ waiting: false, end, winner });
  }

  /** Tells the page when something it shows changed. */
  private tell(change: Partial<RunnerState>): void {
    const { phase, score, scorer } = this.game;
    const next: RunnerState = { ...this.state, phase, score: [...score], scorer, ...change };
    // Played to the end here: said at once, the server's word follows.
    if (next.end === null && phase === 'over' && Math.max(...score) >= WIN) {
      next.end = 'played';
      next.winner = winnerOf(this.game);
      next.waiting = false;
    }
    if (JSON.stringify(next) === JSON.stringify(this.state)) return;
    this.state = next;
    this.options.onState(next);
  }

  /** The rods of the other side, for tests. */
  rodsOf(side: Side = this.other): Game['rods'] {
    return this.game.rods.filter((_, i) => RODS[i].side === side);
  }
}
