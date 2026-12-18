'use strict';

/**
 * Cancellation, in the manner of AbortController: a {@link CancelSource} owns a
 * {@link CancelSignal}, hands the signal to whoever does the work, and calls `cancel()` to ask it to
 * stop.
 */

/** The error a cancelled job's `result` rejects with. */
class CancelledError extends Error {
  /** @param {unknown} [reason] Why the job was cancelled, as given to `cancel`. */
  constructor(reason) {
    super(reason === undefined ? 'The job was cancelled' : `The job was cancelled: ${reason}`);
    this.name = 'CancelledError';
    this.code = 'ECANCELLED';
    this.reason = reason;
  }
}

/** The read side of a cancellation: whether it happened, and a way to hear when it does. */
class CancelSignal {
  constructor() {
    this.cancelled = false;
    this.reason = undefined;
    this._listeners = [];
  }

  /**
   * Call `listener(reason)` once, when the signal is cancelled; at once if it already is.
   * @param {(reason: unknown) => void} listener
   * @returns {() => void} A function that removes the listener.
   */
  onCancel(listener) {
    if (this.cancelled) {
      listener(this.reason);
      return () => {};
    }
    this._listeners.push(listener);
    return () => {
      const index = this._listeners.indexOf(listener);
      if (index !== -1) this._listeners.splice(index, 1);
    };
  }

  /** Throw a {@link CancelledError} when the signal is cancelled. */
  throwIfCancelled() {
    if (this.cancelled) throw new CancelledError(this.reason);
  }
}

/** The write side: owns a signal and cancels it. */
class CancelSource {
  constructor() {
    this.signal = new CancelSignal();
  }

  /**
   * Cancel the signal and call its listeners, in the order they were added. Only the first call
   * does anything.
   * @param {unknown} [reason]
   * @returns {boolean} Whether this call cancelled the signal.
   */
  cancel(reason) {
    const signal = this.signal;
    if (signal.cancelled) return false;
    signal.cancelled = true;
    signal.reason = reason;
    for (const listener of signal._listeners.splice(0)) listener(reason);
    return true;
  }
}

module.exports = { CancelledError, CancelSignal, CancelSource };
