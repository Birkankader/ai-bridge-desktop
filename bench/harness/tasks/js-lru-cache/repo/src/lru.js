'use strict';

/**
 * A least-recently-used cache with a fixed capacity.
 *
 * "Use" means a successful `get` or any `set` of the key. `has`, `peek`, `keys` and `size`
 * never change the order.
 */
class LRUCache {
  /**
   * @param {number} capacity The most entries the cache holds: an integer of at least 1,
   *   otherwise a RangeError is thrown.
   */
  constructor(capacity) {
    throw new Error('not implemented');
  }

  /**
   * The value of `key`, marking it as the most recently used; `undefined` when absent.
   * @param {unknown} key
   */
  get(key) {
    throw new Error('not implemented');
  }

  /**
   * Store `value` under `key` and mark it as the most recently used. When this adds a new key
   * and the cache is then over capacity, the least recently used entry is removed and
   * `onEvict(key, value)` (if given to `setOnEvict`) is called with it.
   * Returns the cache itself, so calls can be chained.
   * @param {unknown} key
   * @param {unknown} value
   */
  set(key, value) {
    throw new Error('not implemented');
  }

  /** Whether `key` is in the cache. Does not change the order. */
  has(key) {
    throw new Error('not implemented');
  }

  /** The value of `key` without marking it as used; `undefined` when absent. */
  peek(key) {
    throw new Error('not implemented');
  }

  /** Remove `key`; returns true when it was there. Does not call onEvict. */
  delete(key) {
    throw new Error('not implemented');
  }

  /** The number of entries. */
  get size() {
    throw new Error('not implemented');
  }

  /** The keys as an array, from the most recently used to the least recently used. */
  keys() {
    throw new Error('not implemented');
  }

  /**
   * Set the function called with (key, value) for each entry removed because of capacity.
   * @param {(key: unknown, value: unknown) => void} onEvict
   */
  setOnEvict(onEvict) {
    throw new Error('not implemented');
  }
}

module.exports = { LRUCache };
