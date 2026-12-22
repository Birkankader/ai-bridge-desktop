/**
 * The foosball game: a ball, eight rods and two sides, in metres and seconds, on the pitch of the
 * office's table. Pure numbers with the randomness passed in, so it is tested without a page and runs the
 * same for a game against the computer, for the one who runs a live match, and, as a prediction between
 * two frames, for the one who plays it from the other side.
 *
 * A side has one input for all its rods, as the mouse gives it: how far they are slid, and the button.
 * Held, its men are turned back out of the ball's way; let go, they kick. Men in front of a ball their own
 * side shot turn out of its way by themselves, so a defender's shot is not stopped by a team mate.
 */

/** Half the pitch's length (x) and width (z), and half a goal's width. */
export const HALF_X = 0.59;
export const HALF_Z = 0.315;
export const GOAL = 0.11;
export const BALL = 0.0175;
/** How high the rods are over the pitch, and how far a man's foot is from the rod. */
export const ROD_HEIGHT = 0.078;
export const MAN = 0.072;
/** Half a foot's thickness (along x) and width (along z). */
export const FOOT_X = 0.009;
export const FOOT_Z = 0.014;
/** Goals that win a match. */
export const WIN = 5;

/** The side that attacks to +x, and the one that attacks to -x. */
export type Side = 0 | 1;

export interface RodSpec {
  side: Side;
  x: number;
  /** Where its men stand on the rod. */
  men: readonly number[];
  /** How far it slides each way. */
  range: number;
}

const GOALIE = { men: [-0.21, 0, 0.21], range: 0.09 };
const DEFENCE = { men: [-0.12, 0.12], range: 0.18 };
const MIDFIELD = { men: [-0.236, -0.118, 0, 0.118, 0.236], range: 0.063 };
const ATTACK = { men: [-0.19, 0, 0.19], range: 0.109 };

/** The rods from one goal to the other, as on every table: goalie, defence, their attack, midfield, … */
export const RODS: readonly RodSpec[] = ([
  [0, GOALIE], [0, DEFENCE], [1, ATTACK], [0, MIDFIELD], [1, MIDFIELD], [0, ATTACK], [1, DEFENCE], [1, GOALIE],
] as const).map(([side, kind], i) => ({ side, x: -0.525 + 0.15 * i, ...kind }));

/** What a side does: where its rods are slid (-1 to 1, along z), the button, and how often it was let go. */
export interface Input {
  slide: number;
  held: boolean;
  kicks: number;
}

export interface Rod {
  z: number;
  vz: number;
  /** The men's angle in the direction their side attacks: 0 hangs down, below 0 is turned back. */
  angle: number;
  /** How fast it turns, in radians a second. */
  spin: number;
  swing: boolean;
}

export type Phase = 'serve' | 'play' | 'goal' | 'over';

export interface Game {
  /** Seconds played, pauses included. */
  time: number;
  phase: Phase;
  /** Seconds left of a serve or of a goal's pause. */
  left: number;
  ball: { x: number; z: number; vx: number; vz: number };
  rods: Rod[];
  score: [number, number];
  /** Who scored last, for the pause after a goal and the serve. */
  scorer: Side | null;
  /** How many kicks of each side were done. */
  kicks: [number, number];
  /** How often the ball was kicked, hit a wall or man, and went in: a sound each. */
  hits: number;
  knocks: number;
  /** How long the ball has hardly moved. */
  still: number;
}

export const SERVE_SECONDS = 1;
export const GOAL_SECONDS = 1.6;
const STEP = 1 / 240;
/** The longest one call advances: a page that was hidden goes on from where it was. */
const MOST = 0.1;
const TOP_SPEED = 2.6;
const SLIDE_SPEED = 1.7;
const KICK_SPIN = 27;
const KICK_END = 1.25;
const BACK_SPIN = 14;
const LIFT_SPIN = 20;
export const LIFTED = -1.15;
/** The most a man may be turned to reach the ball: past it his foot is over it. */
const REACH = 0.8;
/** The same while he only turns back or down: he does not push the ball the wrong way then. */
const REACH_IDLE = 0.35;
const WALL_BOUNCE = 0.75;
const MAN_BOUNCE = 0.35;
const NUDGE_AFTER = 3;

export const REST: Input = { slide: 0, held: false, kicks: 0 };

/** The direction a side attacks. */
export function facing(side: Side): 1 | -1 {
  return side === 0 ? 1 : -1;
}

export function newGame(): Game {
  return {
    time: 0,
    phase: 'serve',
    left: SERVE_SECONDS + 1,
    ball: { x: 0, z: 0, vx: 0, vz: 0 },
    rods: RODS.map(() => ({ z: 0, vz: 0, angle: 0, spin: 0, swing: false })),
    score: [0, 0],
    scorer: null,
    kicks: [0, 0],
    hits: 0,
    knocks: 0,
    still: 0,
  };
}

/** Where a man's foot is along x, for the rod's angle. */
export function footX(spec: RodSpec, angle: number): number {
  return spec.x + facing(spec.side) * MAN * Math.sin(angle);
}

export function clamp(value: number, low: number, high: number): number {
  return Math.min(high, Math.max(low, value));
}

function toward(from: number, to: number, most: number): number {
  return from + clamp(to - from, -most, most);
}

/** Whether a ball its own side shot is about to reach the rod from behind: its men let it through. */
function letsThrough(game: Game, spec: RodSpec): boolean {
  const dir = facing(spec.side);
  const behind = (spec.x - game.ball.x) * dir;
  return game.ball.vx * dir > 0.45 && behind > -0.03 && behind < 0.32;
}

function moveRods(game: Game, inputs: readonly [Input, Input], dt: number): void {
  for (const side of [0, 1] as const) {
    const kicks = inputs[side].kicks;
    if (kicks === game.kicks[side]) continue;
    // A count that went back is another player's page starting over: no kick.
    const kicked = kicks > game.kicks[side];
    game.kicks[side] = kicks;
    if (kicked) RODS.forEach((spec, i) => { if (spec.side === side) game.rods[i].swing = true; });
  }
  RODS.forEach((spec, i) => {
    const rod = game.rods[i];
    const input = inputs[spec.side];
    const z = toward(rod.z, clamp(input.slide, -1, 1) * spec.range, SLIDE_SPEED * dt);
    rod.vz = (z - rod.z) / dt;
    rod.z = z;
    const before = rod.angle;
    if (rod.swing) {
      rod.angle = Math.min(KICK_END, rod.angle + KICK_SPIN * dt);
      if (rod.angle >= KICK_END) rod.swing = false;
    } else {
      const lifted = input.held || letsThrough(game, spec);
      rod.angle = toward(rod.angle, lifted ? LIFTED : 0, (lifted ? LIFT_SPIN : BACK_SPIN) * dt);
    }
    rod.spin = (rod.angle - before) / dt;
  });
}

/** The ball against a point or box edge that moves with (`vx`, `vz`): true when it was hit. */
function bounce(ball: Game['ball'], nx: number, nz: number, vx: number, vz: number, back: number, grip: number): boolean {
  const rx = ball.vx - vx;
  const rz = ball.vz - vz;
  const into = rx * nx + rz * nz;
  if (into >= 0) return false;
  ball.vx -= (1 + back) * into * nx;
  ball.vz -= (1 + back) * into * nz;
  // A little of the sideways speed goes over, so a rod that slides as it kicks gives the ball an angle.
  const tx = -nz;
  const tz = nx;
  const along = rx * tx + rz * tz;
  ball.vx -= grip * along * tx;
  ball.vz -= grip * along * tz;
  return into < -0.12;
}

function hitMen(game: Game): void {
  const ball = game.ball;
  RODS.forEach((spec, i) => {
    if (Math.abs(ball.x - spec.x) > MAN + FOOT_X + BALL) return;
    const rod = game.rods[i];
    if (Math.abs(rod.angle) > (rod.swing ? REACH : REACH_IDLE)) return;
    const x = footX(spec, rod.angle);
    for (const man of spec.men) {
      const z = rod.z + man;
      const dx = ball.x - clamp(ball.x, x - FOOT_X, x + FOOT_X);
      const dz = ball.z - clamp(ball.z, z - FOOT_Z, z + FOOT_Z);
      const away = Math.hypot(dx, dz);
      if (away >= BALL) continue;
      let nx: number;
      let nz: number;
      let out: number;
      if (away > 1e-6) {
        nx = dx / away;
        nz = dz / away;
        out = BALL - away;
      } else {
        // The ball's middle is in the foot: out the way the foot swings, else the nearer face.
        nx = rod.swing ? facing(spec.side) : ball.x >= x ? 1 : -1;
        nz = 0;
        out = FOOT_X + BALL - Math.abs(ball.x - x);
      }
      ball.x += nx * out;
      ball.z += nz * out;
      const vx = facing(spec.side) * MAN * Math.cos(rod.angle) * rod.spin;
      const struck = bounce(ball, nx, nz, rod.swing ? vx : 0, rod.vz, MAN_BOUNCE, 0.3);
      if (struck) {
        if (rod.swing) game.hits += 1;
        else game.knocks += 1;
      }
    }
  });
}

/** The walls, the posts and the goals; whose goal it was when the ball went in. */
function hitWalls(game: Game): Side | null {
  const ball = game.ball;
  const side = HALF_Z - BALL;
  if (Math.abs(ball.z) > side) {
    const n = ball.z > 0 ? -1 : 1;
    ball.z = -n * side;
    if (bounce(ball, 0, n, 0, 0, WALL_BOUNCE, 0.02)) game.knocks += 1;
  }
  if (Math.abs(ball.x) <= HALF_X - BALL) return null;
  const end = ball.x > 0 ? 1 : -1;
  if (Math.abs(ball.z) >= GOAL) {
    ball.x = end * (HALF_X - BALL);
    if (bounce(ball, -end, 0, 0, 0, WALL_BOUNCE, 0.02)) game.knocks += 1;
    return null;
  }
  if (Math.abs(ball.x) < HALF_X) {
    const post = ball.z > 0 ? GOAL : -GOAL;
    const dx = ball.x - end * HALF_X;
    const dz = ball.z - post;
    const away = Math.hypot(dx, dz);
    if (away < BALL && away > 1e-6) {
      ball.x += (dx / away) * (BALL - away);
      ball.z += (dz / away) * (BALL - away);
      if (bounce(ball, dx / away, dz / away, 0, 0, WALL_BOUNCE, 0)) game.knocks += 1;
    }
    return null;
  }
  ball.z = clamp(ball.z, -(GOAL - BALL), GOAL - BALL);
  return end > 0 ? 0 : 1;
}

function moveBall(game: Game, dt: number, random: () => number): Side | null {
  const ball = game.ball;
  // The pitch rises a little along the walls, so the ball never stays in a corner.
  if (Math.abs(ball.z) > 0.255) ball.vz -= Math.sign(ball.z) * 0.6 * dt;
  if (Math.abs(ball.x) > 0.555 && Math.abs(ball.z) >= GOAL) ball.vx -= Math.sign(ball.x) * 0.5 * dt;
  const speed = Math.hypot(ball.vx, ball.vz);
  if (speed > 0) {
    const kept = clamp((speed * (1 - 0.3 * dt) - 0.03 * dt) / speed, 0, TOP_SPEED / speed);
    ball.vx *= kept;
    ball.vz *= kept;
  }
  ball.x += ball.vx * dt;
  ball.z += ball.vz * dt;
  // One that lies still for seconds gets a push, as someone would give the table.
  game.still = speed < 0.06 ? game.still + dt : 0;
  if (game.still > NUDGE_AFTER) {
    const turn = random() * Math.PI * 2;
    ball.vx += Math.cos(turn) * 0.5;
    ball.vz += Math.sin(turn) * 0.35;
    game.still = 0;
  }
  hitMen(game);
  return hitWalls(game);
}

/** The ball back in the middle, rolling toward whoever let the last goal in. */
function serve(game: Game, random: () => number): void {
  const to = game.scorer === null ? (random() < 0.5 ? 1 : -1) : facing(game.scorer);
  game.phase = 'play';
  game.left = 0;
  game.still = 0;
  game.ball = { x: 0, z: (random() - 0.5) * 0.3, vx: to * (0.3 + random() * 0.2), vz: (random() - 0.5) * 0.5 };
}

function stepOnce(game: Game, inputs: readonly [Input, Input], dt: number, random: () => number, referee: boolean): void {
  game.time += dt;
  moveRods(game, inputs, dt);
  if (game.phase === 'play') {
    const scorer = moveBall(game, dt, random);
    if (scorer === null) return;
    if (!referee) {
      // Only the one who runs the match says it is a goal: here the ball waits in it.
      game.ball.x = facing(scorer) * HALF_X;
      game.ball.vx = 0;
      game.ball.vz = 0;
      return;
    }
    game.score[scorer] += 1;
    game.scorer = scorer;
    game.ball = { x: facing(scorer) * (HALF_X + 0.03), z: game.ball.z, vx: 0, vz: 0 };
    game.phase = game.score[scorer] >= WIN ? 'over' : 'goal';
    game.left = GOAL_SECONDS;
    return;
  }
  if (game.phase === 'over') return;
  game.left = Math.max(0, game.left - dt);
  if (game.left > 0 || !referee) return;
  if (game.phase === 'goal') {
    game.phase = 'serve';
    game.left = SERVE_SECONDS;
    game.ball = { x: 0, z: 0, vx: 0, vz: 0 };
  } else {
    serve(game, random);
  }
}

/**
 * The game `seconds` later (a tenth of a second at most). With `referee` false it is a prediction: the
 * ball and the rods move, but nothing is scored and no phase ends until the next frame says so.
 */
export function advance(game: Game, inputs: readonly [Input, Input], seconds: number, random: () => number, referee = true): void {
  const span = clamp(seconds, 0, MOST);
  const steps = Math.ceil(span / STEP);
  for (let i = 0; i < steps; i += 1) stepOnce(game, inputs, span / steps, random, referee);
}

/** Who won, once it is over. */
export function winnerOf(game: Pick<Game, 'phase' | 'score'>): Side | null {
  return game.phase !== 'over' ? null : game.score[0] > game.score[1] ? 0 : 1;
}

// --- frames --------------------------------------------------------------------------------------

const PHASES: readonly Phase[] = ['serve', 'play', 'goal', 'over'];
/** Before the rods: time, phase, left, x, z, vx, vz, the scores, the last scorer, hits, knocks, the kicking rods. */
const HEAD = 13;
/** After them: the host's own input, so the guest's copy moves the host's rods between two frames. */
const TAIL = 3;

const short = (value: number) => Math.round(value * 10_000) / 10_000;

/** The game as the list of numbers the office server carries, with what the one who runs it does now. */
export function writeFrame(game: Game, host: Input): number[] {
  const { ball } = game;
  return [
    short(game.time), PHASES.indexOf(game.phase), short(game.left), short(ball.x), short(ball.z), short(ball.vx), short(ball.vz),
    game.score[0], game.score[1], game.scorer ?? -1, game.hits % 10_000, game.knocks % 10_000,
    game.rods.reduce((mask, rod, i) => mask + (rod.swing ? 2 ** i : 0), 0),
    ...game.rods.flatMap(rod => [short(rod.z), short(rod.angle)]),
    ...writeInput(host),
  ];
}

/** What a frame says; null for one this version cannot read. */
export function readFrame(frame: readonly number[] | null | undefined): Game | null {
  if (!frame || frame.length < HEAD + RODS.length * 2 || !frame.every(Number.isFinite)) return null;
  const [time, phase, left, x, z, vx, vz, first, second, scorer, hits, knocks, swings] = frame;
  if (PHASES[phase] === undefined) return null;
  return {
    ...newGame(),
    time,
    phase: PHASES[phase],
    left,
    ball: { x: clamp(x, -1, 1), z: clamp(z, -1, 1), vx, vz },
    rods: RODS.map((spec, i) => ({
      z: clamp(frame[HEAD + i * 2], -spec.range, spec.range),
      vz: 0,
      angle: clamp(frame[HEAD + i * 2 + 1], -Math.PI, Math.PI),
      spin: 0,
      swing: Math.floor(swings / 2 ** i) % 2 === 1,
    })),
    score: [first, second],
    scorer: scorer === 0 || scorer === 1 ? scorer : null,
    hits,
    knocks,
  };
}

/** What the host did when it sent the frame. */
export function hostInput(frame: readonly number[]): Input {
  return readInput(frame.slice(HEAD + RODS.length * 2, HEAD + RODS.length * 2 + TAIL));
}

/** The other player's input as numbers, and read back; what cannot be read is nobody at the rods. */
export function writeInput(input: Input): number[] {
  return [short(clamp(input.slide, -1, 1)), input.held ? 1 : 0, input.kicks % 10_000];
}

export function readInput(frame: readonly number[] | null | undefined): Input {
  if (!frame || frame.length < 3 || !frame.every(Number.isFinite)) return REST;
  return { slide: clamp(frame[0], -1, 1), held: frame[1] === 1, kicks: frame[2] };
}

/**
 * The guest's own copy of the game brought to a frame of the host: everything as the host has it, except
 * the guest's own rods, which already answer to the guest's hand. `hostKicks` are the kicks in the frame.
 */
export function correct(own: Game, host: Game, side: Side, hostKicks: number): Game {
  return {
    ...host,
    kicks: side === 0 ? [own.kicks[0], hostKicks] : [hostKicks, own.kicks[1]],
    rods: host.rods.map((rod, i) => (RODS[i].side === side ? own.rods[i] : rod)),
  };
}
