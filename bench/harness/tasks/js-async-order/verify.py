HIDDEN = r"""
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const { loadAll, chunk } = require('../src/batch');
const wait = (ms, value) => new Promise((resolve) => setTimeout(() => resolve(value), ms));

test('order with many ids and low concurrency', async () => {
  const ids = Array.from({ length: 12 }, (_, i) => `id${i}`);
  const result = await loadAll(ids, (id) => wait((12 - Number(id.slice(2))) * 3, id), { concurrency: 3 });
  assert.deepEqual(result, ids);
});

test('concurrency is respected', async () => {
  let running = 0;
  let peak = 0;
  const loader = async (id) => {
    running++;
    peak = Math.max(peak, running);
    await wait(5);
    running--;
    return id;
  };
  await loadAll(['a', 'b', 'c', 'd', 'e', 'f', 'g'], loader, { concurrency: 2 });
  assert.equal(peak, 2);
});

test('rejects with the first error and starts nothing after it', async () => {
  const started = [];
  const loader = async (id) => {
    started.push(id);
    await wait(id === 'x' ? 5 : 20);
    if (id === 'x') throw new Error('first');
    if (id === 'y') throw new Error('second');
    return id;
  };
  await assert.rejects(loadAll(['x', 'y', 'z', 'w'], loader, { concurrency: 2 }), /first/);
  await wait(40);
  assert.deepEqual(started, ['x', 'y']);
});

test('empty input and bad concurrency', async () => {
  assert.deepEqual(await loadAll([], async () => 1), []);
  await assert.rejects(loadAll(['a'], async () => 1, { concurrency: 0 }), RangeError);
});

test('chunk unchanged', () => {
  assert.deepEqual(chunk([], 3), []);
  assert.throws(() => chunk([1], 0), RangeError);
});
"""


def verify(ctx):
    ctx.check(ctx.tests_kept("test/batch.test.js"), "existing tests were changed or removed")
    ctx.write("test/hidden.test.js", HIDDEN)
    ctx.passes(["node", "--test"])
