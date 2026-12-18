'use strict';

/**
 * A minimal event emitter: listeners by event name, called synchronously in the order they were
 * added.
 */
class Emitter {
  constructor() {
    this._listeners = new Map();
  }

  /**
   * Add `listener` for `event`.
   * @param {string} event
   * @param {(...args: unknown[]) => void} listener
   * @returns {() => void} A function that removes the listener.
   */
  on(event, listener) {
    if (typeof listener !== 'function') throw new TypeError('listener must be a function');
    let listeners = this._listeners.get(event);
    if (!listeners) {
      listeners = [];
      this._listeners.set(event, listeners);
    }
    listeners.push(listener);
    return () => this.off(event, listener);
  }

  /** Remove `listener` from `event`; returns whether it was there. */
  off(event, listener) {
    const listeners = this._listeners.get(event);
    const index = listeners ? listeners.indexOf(listener) : -1;
    if (index === -1) return false;
    listeners.splice(index, 1);
    return true;
  }

  /** How many listeners `event` has. */
  listenerCount(event) {
    const listeners = this._listeners.get(event);
    return listeners ? listeners.length : 0;
  }

  /**
   * Call the listeners of `event` with `args`. A listener added or removed during the call takes
   * effect from the next one.
   * @returns {boolean} Whether `event` had listeners.
   */
  emit(event, ...args) {
    const listeners = this._listeners.get(event);
    if (!listeners || listeners.length === 0) return false;
    for (const listener of [...listeners]) listener(...args);
    return true;
  }
}

module.exports = { Emitter };
