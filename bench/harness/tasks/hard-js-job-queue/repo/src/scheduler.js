'use strict';

/**
 * Schedulers decide when delayed work runs. The queue never calls `setTimeout` itself: it asks its
 * scheduler, so tests can move time by hand with a {@link ManualScheduler}.
 *
 * A scheduler has two methods:
 * - `now()`: the current time in milliseconds;
 * - `setTimer(callback, delayMs)`: run `callback` once, `delayMs` from now. Returns a timer whose
 *   `cancel()` makes sure the callback never runs.
 */

/** The scheduler of real time; the queue uses it when it is given none. */
const systemScheduler = Object.freeze({
  now() {
    return Date.now();
  },
  setTimer(callback, delayMs) {
    const handle = setTimeout(callback, delayMs);
    return { cancel: () => clearTimeout(handle) };
  },
});

/**
 * A scheduler whose time moves only when told to, for tests.
 *
 * Timers fall due in order of due time, and timers due at the same time in the order they were
 * set. Promise callbacks that are ready (for example the code after an `await` in a job) run before
 * `advance` and `flush` return, and between two timers.
 */
class ManualScheduler {
  /** @param {number} [start] The time to start at, in milliseconds. */
  constructor(start = 0) {
    this._now = start;
    this._timers = [];
    this._sequence = 0;
  }

  now() {
    return this._now;
  }

  setTimer(callback, delayMs) {
    const timer = {
      due: this._now + Math.max(0, delayMs),
      order: this._sequence++,
      callback,
      cancelled: false,
    };
    this._timers.push(timer);
    return {
      cancel: () => {
        timer.cancelled = true;
      },
    };
  }

  /** How many timers are set and have neither run nor been cancelled. */
  get pending() {
    return this._timers.filter((timer) => !timer.cancelled).length;
  }

  /** Let every promise callback that is ready run, without moving time. */
  async flush() {
    await new Promise((resolve) => setImmediate(resolve));
  }

  /**
   * Move time forward by `ms`, running each timer that falls due on the way, with `now()` at its
   * due time while it runs.
   * @param {number} ms
   */
  async advance(ms) {
    const target = this._now + ms;
    for (;;) {
      await this.flush();
      const timer = this._next(target);
      if (!timer) break;
      this._timers.splice(this._timers.indexOf(timer), 1);
      this._now = timer.due;
      timer.callback();
    }
    this._now = target;
    await this.flush();
  }

  _next(until) {
    let next = null;
    for (const timer of this._timers) {
      if (timer.cancelled || timer.due > until) continue;
      if (!next || timer.due < next.due || (timer.due === next.due && timer.order < next.order)) next = timer;
    }
    return next;
  }
}

module.exports = { systemScheduler, ManualScheduler };
