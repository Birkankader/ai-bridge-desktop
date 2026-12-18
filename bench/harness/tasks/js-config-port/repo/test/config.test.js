'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const { load } = require('../src/config');

test('PORT from the environment wins', () => {
  assert.equal(load({ PORT: '4567' }).port, 4567);
});
