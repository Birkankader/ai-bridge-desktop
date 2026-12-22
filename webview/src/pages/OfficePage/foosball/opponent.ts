import { clamp, facing, FOOT_Z, HALF_Z, BALL, MAN, RODS, type Game, type Input, type Side } from './sim';

/**
 * The computer's side of the foosball table. It plays with the same input as a person, one slide for all
 * its rods and one button, and sees the ball a little late and not quite where it is: how late and how far
 * off is all there is to its three levels.
 */

export const LEVELS = ['easy', 'normal', 'hard'] as const;
export type Level = typeof LEVELS[number];

interface Skill {
  /** How old what it sees is, in seconds. */
  late: number;
  /** How far off its aim is, in metres each way. */
  off: number;
  /** How fast its hand moves, in full slides a second. */
  hand: number;
  /** The least time between two kicks, in seconds. */
  rest: number;
}

const SKILLS: Readonly<Record<Level, Skill>> = {
  easy: { late: 0.26, off: 0.04, hand: 3.5, rest: 0.9 },
  normal: { late: 0.15, off: 0.022, hand: 6, rest: 0.5 },
  hard: { late: 0.07, off: 0.009, hand: 11, rest: 0.28 },
};

interface Seen {
  at: number;
  x: number;
  z: number;
  vx: number;
  vz: number;
}

/** Where a ball that rolls straight on is across the pitch, bounced off the side walls. */
export function acrossAt(z: number, vz: number, seconds: number): number {
  const wide = HALF_Z - BALL;
  let at = z + vz * seconds;
  for (let i = 0; i < 6 && Math.abs(at) > wide; i += 1) at = at > 0 ? 2 * wide - at : -2 * wide - at;
  return clamp(at, -wide, wide);
}

export class Opponent {
  private readonly skill: Skill;
  private readonly seen: Seen[] = [];
  private slide = 0;
  private held = false;
  private kicks = 0;
  /** The next moment it may kick, and until when it winds up. */
  private ready = 0;
  private wind = 0;
  /** How far off it aims now, chosen anew now and then. */
  private miss = 0;
  private missUntil = 0;

  constructor(level: Level, private readonly side: Side, private readonly random: () => number) {
    this.skill = SKILLS[level];
  }

  /** What it does now, `seconds` after it was last asked. */
  play(game: Game, seconds: number): Input {
    const now = game.time;
    this.seen.push({ at: now, ...game.ball });
    while (this.seen.length > 1 && this.seen[1].at <= now - this.skill.late) this.seen.shift();
    if (now >= this.missUntil) {
      this.miss = (this.random() * 2 - 1) * this.skill.off;
      this.missUntil = now + 0.35 + this.random() * 0.4;
    }
    if (game.phase !== 'play') {
      this.held = false;
      this.move(0, seconds);
      return this.input();
    }
    const ball = this.seen[0];
    const dir = facing(this.side);
    const ahead = (i: number) => (ball.x - RODS[i].x) * dir;
    const mine = RODS.map((_, i) => i).filter(i => RODS[i].side === this.side);
    const reach = mine.find(i => Math.abs(ahead(i)) < MAN * 0.95);
    // The rod to mind: the one that can reach the ball, else the nearest between it and the own goal.
    const minded = reach ?? mine.filter(i => ahead(i) > 0).sort((a, b) => ahead(a) - ahead(b))[0] ?? mine[this.side === 0 ? 0 : mine.length - 1];
    const spec = RODS[minded];
    // Coming at it, the place where it will cross the rod; else where it is.
    const closing = -ball.vx * dir;
    const wait = reach === undefined && closing > 0.1 ? clamp(ahead(minded) / closing, 0, 0.8) : 0;
    const at = acrossAt(ball.z, ball.vz, wait) + this.miss;
    const slides = spec.men
      .map(man => (at - man) / spec.range)
      .sort((a, b) => Math.abs(a - this.slide) - Math.abs(b - this.slide));
    this.move(clamp(slides.find(slide => Math.abs(slide) <= 1) ?? slides[0], -1, 1), seconds);

    if (this.held) {
      // Wound up over a ball that lay behind the men: let go once they are back far enough.
      if (now >= this.wind) this.kick(now);
    } else if (reach !== undefined && now >= this.ready) {
      const lined = spec.men.some(man => Math.abs(game.rods[reach].z + man - ball.z) < FOOT_Z + BALL * 0.6);
      if (lined && ahead(reach) > 0.012) {
        this.kick(now);
      } else if (lined) {
        this.held = true;
        this.wind = now + 0.09;
      }
    }
    return this.input();
  }

  private kick(now: number): void {
    this.held = false;
    this.kicks += 1;
    this.ready = now + this.skill.rest * (0.7 + this.random() * 0.6);
  }

  private move(to: number, seconds: number): void {
    const most = this.skill.hand * seconds;
    this.slide += clamp(to - this.slide, -most, most);
  }

  private input(): Input {
    return { slide: this.slide, held: this.held, kicks: this.kicks };
  }
}
