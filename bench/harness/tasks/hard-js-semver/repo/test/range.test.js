'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const { parseRange, satisfies, maxSatisfying } = require('../src/range');

test('caret range', () => {
  assert.equal(satisfies('1.4.0', '^1.2.3'), true);
  assert.equal(satisfies('2.0.0', '^1.2.3'), false);
});

test('parseRange of an exact version and of a caret', () => {
  assert.deepEqual(parseRange('1.2.3'), [['=1.2.3']]);
  assert.deepEqual(parseRange('^1.2.3 || 1.2.x'), [['>=1.2.3', '<2.0.0'], ['>=1.2.0', '<1.3.0']]);
});

test('maxSatisfying picks the highest match', () => {
  assert.equal(maxSatisfying(['1.0.0', '1.5.0', '2.0.0'], '1.x'), '1.5.0');
});
