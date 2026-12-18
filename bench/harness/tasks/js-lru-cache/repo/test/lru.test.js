'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const { LRUCache } = require('../src/lru');

test('basic get and set', () => {
  const cache = new LRUCache(2);
  cache.set('a', 1);
  assert.equal(cache.get('a'), 1);
  assert.equal(cache.get('missing'), undefined);
});
