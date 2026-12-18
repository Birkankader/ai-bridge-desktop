'use strict';

/**
 * Exponential backoff: how long a failed job waits before it is run again.
 */

const DEFAULTS = Object.freeze({ base: 100, factor: 2, max: 30_000 });

function checkNumber(name, value, minimum) {
  if (typeof value !== 'number' || !Number.isFinite(value) || value < minimum) {
    throw new RangeError(`backoff.${name} must be a finite number of at least ${minimum}, got ${value}`);
  }
}

/**
 * @param {{ base?: number, factor?: number, max?: number }} [options]
 *   `base`: the delay before the first retry, in ms; `factor`: how much each later delay grows;
 *   `max`: the longest delay.
 * @returns {{ base: number, factor: number, max: number, delay: (retry: number) => number }}
 */
function createBackoff(options = {}) {
  const { base, factor, max } = { ...DEFAULTS, ...options };
  checkNumber('base', base, 0);
  checkNumber('factor', factor, 1);
  checkNumber('max', max, 0);
  return {
    base,
    factor,
    max,
    /**
     * The delay before retry number `retry` (1 for the first retry): `base * factor^(retry - 1)`,
     * at most `max`.
     */
    delay(retry) {
      if (!Number.isInteger(retry) || retry < 1) throw new RangeError(`retry must be an integer of at least 1, got ${retry}`);
      return Math.min(max, base * factor ** (retry - 1));
    },
  };
}

module.exports = { createBackoff, DEFAULTS };
