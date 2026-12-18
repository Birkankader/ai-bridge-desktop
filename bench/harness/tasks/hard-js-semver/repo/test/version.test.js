'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const { parseVersion, compareVersions, formatVersion } = require('../src/version');

test('parses a full version', () => {
  assert.deepEqual(parseVersion('1.2.3-rc.1+build.05'), {
    major: 1,
    minor: 2,
    patch: 3,
    prerelease: ['rc', '1'],
    build: ['build', '05'],
  });
});

test('accepts one leading v and surrounding whitespace', () => {
  assert.equal(formatVersion(parseVersion('  v1.2.3+meta ')), '1.2.3');
});

test('rejects what is not a version', () => {
  for (const text of ['1.2', '1.2.3.4', '01.2.3', '1.2.3-', '1.2.3-rc.01', '=1.2.3', 'vv1.2.3', '', null, 1]) {
    assert.equal(parseVersion(text), null, String(text));
  }
});

test('orders by precedence', () => {
  const ordered = [
    '1.0.0-alpha',
    '1.0.0-alpha.1',
    '1.0.0-alpha.beta',
    '1.0.0-beta',
    '1.0.0-beta.2',
    '1.0.0-beta.11',
    '1.0.0-rc.1',
    '1.0.0',
    '1.0.1',
    '1.1.0',
    '2.0.0',
  ];
  for (let i = 0; i + 1 < ordered.length; i++) {
    assert.equal(compareVersions(ordered[i], ordered[i + 1]), -1, `${ordered[i]} < ${ordered[i + 1]}`);
    assert.equal(compareVersions(ordered[i + 1], ordered[i]), 1);
  }
  assert.equal(compareVersions('1.2.3+a', '1.2.3+b'), 0);
});
