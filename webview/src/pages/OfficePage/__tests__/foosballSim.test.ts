import { describe, expect, it } from 'vitest';
import { acrossAt, LEVELS, Opponent } from '../foosball/opponent';
import {
  advance, BALL, correct, GOAL, HALF_X, HALF_Z, hostInput, newGame, readFrame, readInput, REST, RODS, WIN, winnerOf, writeFrame, writeInput,
  type Game, type Input,
} from '../foosball/sim';

/** The same numbers every run. */
function seeded(seed: number): () => number {
  let state = seed;
  return () => {
    state = (state * 1664525 + 1013904223) % 4294967296;
    return state / 4294967296;
  };
}

/** A game in play with the ball where the test wants it. */
function playing(ball: Partial<Game['ball']>): Game {
  return { ...newGame(), phase: 'play', left: 0, ball: { x: 0, z: 0, vx: 0, vz: 0, ...ball } };
}

const PULLED: Input = { slide: 0, held: true, kicks: 0 };
const FRAME = 1 / 60;

function run(game: Game, seconds: number, inputs: [Input, Input], random = seeded(1), referee = true): void {
  for (let t = 0; t < seconds; t += FRAME) advance(game, inputs, FRAME, random, referee);
}

describe('the foosball game', () => {
  it('has four rods a side, mirrored', () => {
    expect(RODS.map(rod => rod.side)).toEqual([0, 0, 1, 0, 1, 0, 1, 1]);
    RODS.forEach((rod, i) => {
      const other = RODS[RODS.length - 1 - i];
      expect(rod.x).toBeCloseTo(-other.x);
      expect(rod.men).toEqual(other.men);
      // No man slides into a wall.
      expect(Math.max(...rod.men) + rod.range).toBeLessThan(HALF_Z);
    });
  });

  it('begins with a serve and then plays', () => {
    const game = newGame();
    expect(game.phase).toBe('serve');
    run(game, 3, [REST, REST]);
    expect(game.phase).toBe('play');
  });

  it('slides the rods to where the hand is, within their reach', () => {
    const game = playing({ x: 0, z: 0.29 });
    run(game, 0.6, [{ ...REST, slide: 1 }, { ...REST, slide: -1 }]);
    RODS.forEach((rod, i) => expect(game.rods[i].z).toBeCloseTo(rod.side === 0 ? rod.range : -rod.range, 3));
  });

  it.each([0, 1] as const)('a kick of side %i sends the ball the way it attacks', side => {
    const attack = RODS.findIndex(rod => rod.side === side && rod.men.length === 3 && Math.abs(rod.x) < 0.4);
    const way = side === 0 ? 1 : -1;
    // Just in front of the middle man, everyone else lifted out of the way.
    const game = playing({ x: RODS[attack].x + way * 0.03 });
    const inputs = (kicks: number): [Input, Input] => (side === 0 ? [{ ...REST, kicks }, PULLED] : [PULLED, { ...REST, kicks }]);
    run(game, 0.2, inputs(0));
    advance(game, inputs(1), FRAME, seeded(1));
    let fastest = 0;
    for (let i = 0; i < 20; i += 1) {
      advance(game, inputs(1), FRAME, seeded(1));
      if (Math.sign(game.ball.vx) === way) fastest = Math.max(fastest, Math.abs(game.ball.vx));
    }
    expect(fastest).toBeGreaterThan(1);
    expect(game.hits).toBeGreaterThan(0);
  });

  it('counts a goal once, and serves again', () => {
    const game = playing({ x: HALF_X - 0.01, vx: 2 });
    run(game, 0.5, [REST, PULLED]);
    expect(game.score).toEqual([1, 0]);
    expect(game.phase).toBe('goal');
    expect(game.scorer).toBe(0);
    run(game, 1.4, [REST, PULLED]);
    expect(game.phase).toBe('serve');
    expect(game.score).toEqual([1, 0]);
  });

  it('ends at five goals and stands then', () => {
    const game = playing({ x: -HALF_X + 0.01, vx: -2 });
    game.score = [3, WIN - 1];
    run(game, 3, [PULLED, REST]);
    expect(game.phase).toBe('over');
    expect(winnerOf(game)).toBe(1);
    run(game, 2, [REST, REST]);
    expect(game.score).toEqual([3, WIN]);
  });

  it('leaves goals to the one who runs the game', () => {
    const game = playing({ x: HALF_X - 0.01, vx: 2 });
    run(game, 1, [REST, PULLED], seeded(1), false);
    expect(game.score).toEqual([0, 0]);
  });

  it('keeps the ball on the table and never stuck, whatever the hands do', () => {
    const random = seeded(7);
    const game = newGame();
    const inputs: [Input, Input] = [{ ...REST }, { ...REST }];
    let longest = 0;
    for (let i = 0; i < 60 * 90 && game.phase !== 'over'; i += 1) {
      for (const input of inputs) {
        if (random() < 0.05) input.slide = random() * 2 - 1;
        if (random() < 0.05) input.held = !input.held;
        if (random() < 0.05) input.kicks += 1;
      }
      advance(game, inputs, FRAME, random);
      const { x, z } = game.ball;
      expect(Number.isFinite(x) && Number.isFinite(z)).toBe(true);
      expect(Math.abs(z)).toBeLessThanOrEqual(HALF_Z - BALL + 0.002);
      if (Math.abs(x) > HALF_X) expect(Math.abs(z)).toBeLessThanOrEqual(GOAL + 0.002);
      longest = Math.max(longest, game.still);
    }
    expect(longest).toBeLessThan(5);
  });
});

describe('what the two sides say to each other', () => {
  it('a frame carries the game and the hand of the one who runs it', () => {
    const game = newGame();
    const inputs: [Input, Input] = [{ slide: 0.4, held: false, kicks: 2 }, { slide: -0.3, held: true, kicks: 0 }];
    run(game, 4, inputs);
    const frame = writeFrame(game, inputs[0]);
    // The office server takes no more than 48 numbers.
    expect(frame.length).toBeLessThanOrEqual(48);
    expect(frame.every(Number.isFinite)).toBe(true);
    const read = readFrame(JSON.parse(JSON.stringify(frame)));
    expect(read?.phase).toBe(game.phase);
    expect(read?.score).toEqual(game.score);
    expect(read?.ball.x).toBeCloseTo(game.ball.x, 3);
    read?.rods.forEach((rod, i) => {
      expect(rod.z).toBeCloseTo(game.rods[i].z, 3);
      expect(rod.swing).toBe(game.rods[i].swing);
    });
    expect(hostInput(frame)).toEqual(inputs[0]);
    expect(readInput(writeInput(inputs[1]))).toEqual(inputs[1]);
  });

  it('reads nothing out of what is no frame', () => {
    for (const frame of [null, undefined, [], [1, 2, 3], new Array(40).fill(Number.NaN), new Array(40).fill(99)]) {
      expect(readFrame(frame as number[] | null | undefined)).toBeNull();
    }
    expect(readInput([])).toEqual(REST);
  });

  it('a correction keeps the own rods and takes the rest', () => {
    const own = playing({ x: 0.1 });
    own.kicks = [1, 4];
    own.rods[7].z = 0.05;
    own.rods[0].z = 0.05;
    const host = playing({ x: 0.3 });
    const next = correct(own, host, 1, 6);
    expect(next.ball.x).toBe(0.3);
    expect(next.rods[7].z).toBe(0.05);
    expect(next.rods[0].z).toBe(0);
    // The kicks its frame shows already swung count as done; the own ones are the own hand's.
    expect(next.kicks).toEqual([6, 4]);
  });
});

describe('the computer', () => {
  it('knows where the ball comes across, walls included', () => {
    expect(acrossAt(0, 0.1, 1)).toBeCloseTo(0.1);
    const bounced = acrossAt(0.2, 0.5, 1);
    expect(Math.abs(bounced)).toBeLessThanOrEqual(HALF_Z);
  });

  it('plays better the harder it is', () => {
    let wins = 0;
    for (let i = 0; i < 6; i += 1) {
      const random = seeded(i + 1);
      const game = newGame();
      const easy = new Opponent(LEVELS[0], 0, random);
      const hard = new Opponent(LEVELS[2], 1, random);
      for (let t = 0; t < 600 && game.phase !== 'over'; t += 1 / 30) {
        advance(game, [easy.play(game, 1 / 30), hard.play(game, 1 / 30)], 1 / 30, random);
      }
      expect(game.phase).toBe('over');
      if (winnerOf(game) === 1) wins += 1;
    }
    expect(wins).toBeGreaterThanOrEqual(5);
  });
});
