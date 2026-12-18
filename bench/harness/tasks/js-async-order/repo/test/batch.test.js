'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const { loadAll, chunk } = require('../src/batch');

const wait = (ms, value) => new Promise((resolve) => setTimeout(() => resolve(value), ms));

test('results keep the order of the ids', async () => {
  const delays = { a: 30, b: 5, c: 15 };
  const result = await loadAll(['a', 'b', 'c'], (id) => wait(delays[id], id.toUpperCase()), { concurrency: 3 });
  assert.deepEqual(result, ['A', 'B', 'C']);
});

test('a failing load rejects', async () => {
  const loader = async (id) => {
    if (id === 'bad') throw new Error('boom');
    return id;
  };
  await assert.rejects(loadAll(['ok', 'bad', 'ok2'], loader, { concurrency: 1 }), /boom/);
});

test('chunk', () => {
  assert.deepEqual(chunk([1, 2, 3, 4, 5], 2), [[1, 2], [3, 4], [5]]);
});
