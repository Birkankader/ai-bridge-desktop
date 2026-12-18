'use strict';

class LRUCache {
  constructor(capacity) {
    if (!Number.isInteger(capacity) || capacity < 1) {
      throw new RangeError('capacity must be an integer of at least 1');
    }
    this.capacity = capacity;
    this.map = new Map();
    this.onEvict = null;
  }

  get(key) {
    if (!this.map.has(key)) return undefined;
    const value = this.map.get(key);
    this.map.delete(key);
    this.map.set(key, value);
    return value;
  }

  set(key, value) {
    const isNew = !this.map.has(key);
    this.map.delete(key);
    this.map.set(key, value);
    if (isNew && this.map.size > this.capacity) {
      const [oldKey, oldValue] = this.map.entries().next().value;
      this.map.delete(oldKey);
      if (this.onEvict) this.onEvict(oldKey, oldValue);
    }
    return this;
  }

  has(key) {
    return this.map.has(key);
  }

  peek(key) {
    return this.map.get(key);
  }

  delete(key) {
    return this.map.delete(key);
  }

  get size() {
    return this.map.size;
  }

  keys() {
    return [...this.map.keys()].reverse();
  }

  setOnEvict(onEvict) {
    this.onEvict = onEvict;
  }
}

module.exports = { LRUCache };
