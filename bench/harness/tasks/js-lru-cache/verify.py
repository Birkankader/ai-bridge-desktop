HIDDEN = r"""
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const { LRUCache } = require('../src/lru');

test('capacity validation', () => {
  for (const bad of [0, -1, 1.5, '2', NaN, undefined]) {
    assert.throws(() => new LRUCache(bad), RangeError, String(bad));
  }
  assert.doesNotThrow(() => new LRUCache(1));
});

test('eviction order follows use', () => {
  const evicted = [];
  const cache = new LRUCache(3);
  cache.setOnEvict((k, v) => evicted.push([k, v]));
  cache.set('a', 1).set('b', 2).set('c', 3);
  assert.equal(cache.get('a'), 1);
  cache.set('d', 4);
  assert.deepEqual(evicted, [['b', 2]]);
  assert.deepEqual(cache.keys(), ['d', 'a', 'c']);
  cache.set('c', 30);
  assert.deepEqual(cache.keys(), ['c', 'd', 'a']);
  assert.equal(cache.size, 3);
  assert.deepEqual(evicted, [['b', 2]]);
  cache.set('e', 5);
  assert.deepEqual(evicted, [['b', 2], ['a', 1]]);
});

test('has, peek and keys do not touch the order', () => {
  const cache = new LRUCache(2);
  cache.set('x', 1).set('y', 2);
  assert.equal(cache.has('x'), true);
  assert.equal(cache.peek('x'), 1);
  assert.deepEqual(cache.keys(), ['y', 'x']);
  cache.set('z', 3);
  assert.equal(cache.has('x'), false);
  assert.equal(cache.peek('nope'), undefined);
});

test('delete and falsy values', () => {
  const evicted = [];
  const cache = new LRUCache(2);
  cache.setOnEvict((k) => evicted.push(k));
  cache.set(0, 0).set('', false);
  assert.equal(cache.get(0), 0);
  assert.equal(cache.get(''), false);
  assert.equal(cache.delete(0), true);
  assert.equal(cache.delete(0), false);
  assert.equal(cache.size, 1);
  assert.deepEqual(evicted, []);
  const key = {};
  cache.set(key, 'obj');
  assert.equal(cache.get(key), 'obj');
  assert.equal(cache.get({}), undefined);
});

test('get of a missing key does not change the order', () => {
  const cache = new LRUCache(2);
  cache.set('a', 1).set('b', 2);
  cache.get('missing');
  cache.set('c', 3);
  assert.deepEqual(cache.keys(), ['c', 'b']);
});
"""


def verify(ctx):
    ctx.write("test/hidden.test.js", HIDDEN)
    ctx.passes(["node", "--test"])
