/**
 * What a figure's arms, head and body do while it uses something or carries a thing (uses.ts): each a
 * function of the time, laid over the figure's own standing or seated pose by character.ts. Pure
 * numbers, so it is tested without a renderer.
 */

export const GESTURES = [
  'carry', 'read', 'write', 'warm', 'press', 'feed', 'piano', 'arcade', 'stretch', 'dance', 'think', 'pat', 'wave', 'clap', 'cheer', 'push',
] as const;
export type Gesture = typeof GESTURES[number];

/** The turns laid over a pose. Shoulders: forward (negative) and out to the side; elbows: bent forward (negative) and in. */
export interface GesturePose {
  leftX: number;
  leftZ: number;
  leftBend: number;
  leftIn: number;
  rightX: number;
  rightZ: number;
  rightBend: number;
  rightIn: number;
  /** The body forward (positive), to the side and round, and up off the floor in metres. */
  lean: number;
  sway: number;
  twist: number;
  hop: number;
  headX: number;
  headY: number;
  headZ: number;
}

const REST: GesturePose = {
  leftX: 0.04, leftZ: 0.1, leftBend: -0.25, leftIn: -0.05,
  rightX: 0.04, rightZ: -0.1, rightBend: -0.25, rightIn: 0.05,
  lean: 0.03, sway: 0, twist: 0, hop: 0, headX: 0, headY: 0, headZ: 0,
};

/** Both arms alike. */
function both(x: number, z: number, bend: number, inward = 0): Partial<GesturePose> {
  return { leftX: x, leftZ: z, leftBend: bend, leftIn: -inward, rightX: x, rightZ: -z, rightBend: bend, rightIn: inward };
}

/** How a gesture stands at `t` seconds. */
export function gesturePose(gesture: Gesture, t: number): GesturePose {
  switch (gesture) {
    case 'carry':
      return { ...REST, ...both(-1.0, 0.2, -0.55), lean: -0.06 };
    case 'read':
      return { ...REST, ...both(-0.72, 0.12, -1.2, 0.42), lean: 0.05, headX: 0.32, headY: Math.sin(t * 0.9) * 0.14 };
    case 'write':
      return {
        ...REST, rightX: -1.75 + Math.sin(t * 3.1) * 0.12, rightZ: -0.1 + Math.sin(t * 1.3) * 0.28, rightBend: -0.45 + Math.sin(t * 6.2) * 0.12,
        lean: 0.06, headX: -0.08, headY: Math.sin(t * 1.3) * 0.16,
      };
    case 'warm':
      return { ...REST, ...both(-1.15 + Math.sin(t * 1.4) * 0.04, 0.16, -0.35, 0.12 + Math.sin(t * 5) * 0.05), lean: 0.08, headX: 0.14 };
    case 'press':
      return { ...REST, rightX: -1.35, rightBend: -0.35, lean: 0.08, headX: 0.06 };
    case 'feed':
      return { ...REST, rightX: -1.55, rightZ: 0.05, rightBend: -0.75, rightIn: 0.1 + Math.sin(t * 9) * 0.16, lean: 0.1, headX: 0.12 };
    case 'piano':
      return {
        ...REST, ...both(-0.95, 0.14 + Math.sin(t * 1.1) * 0.1, -0.62),
        leftBend: -0.62 + Math.sin(t * 7.3) * 0.1, rightBend: -0.62 + Math.sin(t * 9.1 + 1) * 0.1,
        lean: 0.12 + Math.sin(t * 1.1) * 0.05, sway: Math.sin(t * 1.1) * 0.06, headX: 0.12 + Math.sin(t * 2.2) * 0.06, headY: Math.sin(t * 0.7) * 0.2,
      };
    case 'arcade':
      return {
        ...REST, ...both(-0.9, 0.12, -0.6, 0.12), leftIn: -0.12 + Math.sin(t * 8) * 0.16, rightBend: -0.6 + Math.max(0, Math.sin(t * 13)) * 0.12,
        lean: 0.1, sway: Math.sin(t * 2.6) * 0.05, headX: 0.02, headY: Math.sin(t * 2.6) * 0.1,
      };
    case 'stretch': {
      // Arms up, then over to one side and to the other.
      const side = Math.sin(t * 0.9);
      return { ...REST, ...both(-2.95, 0.16, -0.12), lean: 0, sway: side * 0.34, headZ: side * 0.12, headX: -0.1 };
    }
    case 'dance': {
      const beat = t * 7;
      return {
        ...REST, leftX: -1.6 + Math.sin(beat) * 0.7, rightX: -1.6 - Math.sin(beat) * 0.7, leftZ: 0.4, rightZ: -0.4, leftBend: -0.9, rightBend: -0.9,
        sway: Math.sin(beat / 2) * 0.16, twist: Math.sin(beat / 2) * 0.35, hop: Math.abs(Math.sin(beat / 2)) * 0.055, headX: Math.sin(beat) * 0.08, headZ: Math.sin(beat / 2) * 0.12,
      };
    }
    case 'think':
      return { ...REST, rightX: -0.85, rightZ: 0.12, rightBend: -2.1, rightIn: 0.3, leftX: -0.45, leftBend: -1.5, leftIn: -0.9, headX: -0.04, headY: Math.sin(t * 0.7) * 0.3, headZ: 0.08 };
    case 'pat':
      return { ...REST, rightX: -1.1 + Math.sin(t * 7) * 0.12, rightBend: -0.25, lean: 0.24, headX: 0.22 };
    case 'wave':
      return { ...REST, rightX: -2.7, rightZ: -0.35, rightBend: -0.35, rightIn: Math.sin(t * 9) * 0.5, headZ: -0.08 };
    case 'clap': {
      const apart = Math.abs(Math.sin(t * 9)) * 0.4;
      return { ...REST, ...both(-1.15, 0.1, -0.95, 0.75 - apart), headX: -0.04 };
    }
    case 'push':
      return { ...REST, ...both(-1.12 + Math.sin(t * 5) * 0.05, 0.08, -0.2, 0.08), lean: 0.3, headX: -0.12 };
    case 'cheer':
      return { ...REST, ...both(-2.8 + Math.sin(t * 12) * 0.12, 0.35, -0.2), hop: Math.abs(Math.sin(t * 6)) * 0.09, headX: -0.14 };
  }
}
