'use strict';

/**
 * A worker pool: runs items through one worker function, at most `concurrency` at a time, in the
 * order they were pushed. It knows nothing about jobs, retries or events; it only counts slots.
 */
class WorkerPool {
  /**
   * @param {(item: unknown) => Promise<void>} worker Runs one item; the slot is free again when the
   *   promise it returns settles.
   * @param {number} concurrency How many items may run at the same time; an integer of at least 1.
   */
  constructor(worker, concurrency) {
    if (typeof worker !== 'function') throw new TypeError('worker must be a function');
    if (!Number.isInteger(concurrency) || concurrency < 1) {
      throw new RangeError(`concurrency must be an integer of at least 1, got ${concurrency}`);
    }
    this._worker = worker;
    this._concurrency = concurrency;
    this._waiting = [];
    this._active = 0;
    /** Called each time the pool has nothing running and nothing waiting. */
    this.onIdle = () => {};
  }

  /** How many items are running. */
  get active() {
    return this._active;
  }

  /** How many items wait for a free slot. */
  get waiting() {
    return this._waiting.length;
  }

  /** Add `item` at the end of the line; it starts as soon as a slot is free. */
  push(item) {
    this._waiting.push(item);
    this._fill();
  }

  /**
   * Take `item` out of the line before it starts.
   * @returns {boolean} Whether it was waiting.
   */
  remove(item) {
    const index = this._waiting.indexOf(item);
    if (index === -1) return false;
    this._waiting.splice(index, 1);
    return true;
  }

  _fill() {
    while (this._active < this._concurrency && this._waiting.length > 0) {
      this._start(this._waiting.shift());
    }
  }

  _start(item) {
    this._active += 1;
    Promise.resolve()
      .then(() => this._worker(item))
      .then(() => {
        this._active -= 1;
        this._fill();
        if (this._active === 0 && this._waiting.length === 0) this.onIdle();
      })
      .catch(() => {
        // The worker reports its own failures; the pool only counts slots.
      });
  }
}

module.exports = { WorkerPool };
