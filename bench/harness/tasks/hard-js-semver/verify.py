HIDDEN = r"""
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const { parseRange, satisfies, maxSatisfying } = require('../src/range');

// [version, range, expected]
const SATISFIES = [
  // caret
  ['1.2.3', '^1.2.3', true],
  ['1.9.9', '^1.2.3', true],
  ['2.0.0', '^1.2.3', false],
  ['1.2.2', '^1.2.3', false],
  ['0.2.5', '^0.2.3', true],
  ['0.3.0', '^0.2.3', false],
  ['0.0.3', '^0.0.3', true],
  ['0.0.4', '^0.0.3', false],
  ['0.0.2', '^0.0.3', false],
  ['0.0.9', '^0.0', true],
  ['0.1.0', '^0.0', false],
  ['0.9.9', '^0.x', true],
  ['1.0.0', '^0.x', false],
  ['1.9.0', '^1.2.x', true],
  ['1.1.9', '^1.2.x', false],
  ['0.0.7', '^0.0.x', true],
  ['0.1.0', '^0.0.x', false],
  // tilde
  ['1.9.0', '~1', true],
  ['2.0.0', '~1', false],
  ['1.2.9', '~1.2.3', true],
  ['1.3.0', '~1.2.3', false],
  ['1.2.0', '~1.2', true],
  ['0.2.9', '~0.2.3', true],
  ['0.3.0', '~0.2.3', false],
  // x-ranges, ||, hyphens
  ['1.2.7', '1.2.x || >=2.0.0 <2.1.0', true],
  ['2.0.5', '1.2.x || >=2.0.0 <2.1.0', true],
  ['2.1.0', '1.2.x || >=2.0.0 <2.1.0', false],
  ['1.3.0', '1.2.x || >=2.0.0 <2.1.0', false],
  ['2.3.9', '1.2.3 - 2.3', true],
  ['2.4.0', '1.2.3 - 2.3', false],
  ['1.2.3', '1.2.3 - 2.3', true],
  ['1.2.2', '1.2.3 - 2.3', false],
  ['2.3.4', '1.2 - 2.3.4', true],
  ['2.3.5', '1.2 - 2.3.4', false],
  ['1.2.0', '1.2 - 2.3.4', true],
  ['2.9.9', '1.2.3 - 2', true],
  ['3.0.0', '1.2.3 - 2', false],
  ['2.4.0', '1.x||2.x', true],
  ['5.0.0', '1.x||2.x', false],
  ['1.0.0', '1.X', true],
  ['5.0.0', '1.2.3 ||', true],
  ['0.0.0', '*', true],
  ['3.0.0', '', true],
  ['3.0.0', '   ', true],
  // x-ranges with operators
  ['1.3.0', '>1.2', true],
  ['1.2.9', '>1.2', false],
  ['2.0.0', '>1', true],
  ['1.9.9', '>1', false],
  ['1.2.9', '<=1.2', true],
  ['1.3.0', '<=1.2', false],
  ['1.1.9', '<1.2', true],
  ['1.2.0', '<1.2', false],
  ['1.2.0', '>=1.2', true],
  ['1.0.0', '>*', false],
  ['0.0.0', '<*', false],
  ['9.9.9', '<=*', true],
  // prereleases
  ['1.2.3-beta.3', '^1.2.3-beta.2', true],
  ['1.2.3-beta.1', '^1.2.3-beta.2', false],
  ['1.2.4-beta.3', '^1.2.3-beta.2', false],
  ['1.2.3', '^1.2.3-beta.2', true],
  ['1.3.0-alpha', '^1.2.3', false],
  ['1.3.0-alpha', '~1.2.3-beta', false],
  ['1.2.3-rc', '~1.2.3-beta', true],
  ['1.0.0-rc.1', '*', false],
  ['1.0.0-rc.1', '>=1.0.0-rc.0', true],
  ['1.0.0-rc.10', '>=1.0.0-rc.9', true],
  ['1.0.0-rc.1', '>=0.9.0 <1.0.0', false],
  ['1.0.0-rc.1', '>=0.9.0 <1.0.0-rc.2', true],
  ['1.0.0-rc.2', '>=0.9.0 <1.0.0-rc.2', false],
  ['1.2.3-2.3.4', '1.2.3-2.3.4', true],
  ['2.0.0', '1.2.3-2.3.4', false],
  ['1.2.3-beta', '1.2.3-alpha - 1.2.3', true],
  ['1.2.3-alpha.beta', '>1.2.3-alpha.1', true],
  ['1.2.3-alpha', '<1.2.3-alpha.1', true],
  ['1.2.3-alpha.1', '1.2.3-alpha.1 || 2.x', true],
  ['0.0.3-beta', '^0.0.3-alpha', true],
  ['0.0.4-beta', '^0.0.3-alpha', false],
  // whitespace, v and build metadata
  ['1.5.0', '>= 1.2.3  <  2', true],
  ['2.0.0', '>= 1.2.3  <  2', false],
  ['1.5.0', '>=1.2.3\t<2', true],
  ['1.2.3', '^ 1.2.3', true],
  ['1.2.4', '~ 1.2.3', true],
  ['1.5.0', '  ^1.2.3  ||  ~0.1  ', true],
  ['v1.2.3', '1.2.3', true],
  [' 1.2.3 ', '=1.2.3', true],
  ['1.2.3+build.9', '=1.2.3', true],
  ['1.2.3', '=v1.2.3+build.5', true],
  ['1.2.4', '>=v1.2', true],
  // not versions
  ['1.2', '*', false],
  ['01.2.3', '*', false],
  ['1.2.3.4', '*', false],
  ['1.2.3-', '*', false],
  [null, '*', false],
  [undefined, '>=1', false],
  [123, '*', false],
];

test('satisfies', () => {
  const wrong = [];
  for (const [version, range, expected] of SATISFIES) {
    let got;
    try {
      got = satisfies(version, range);
    } catch (error) {
      got = `throws ${error && error.name}`;
    }
    if (got !== expected) wrong.push(`satisfies(${JSON.stringify(version)}, ${JSON.stringify(range)}) = ${got}, expected ${expected}`);
  }
  assert.deepEqual(wrong, []);
});

const PARSED = [
  ['^1.2.3', [['>=1.2.3', '<2.0.0']]],
  ['^0.2.3', [['>=0.2.3', '<0.3.0']]],
  ['^0.0.3', [['>=0.0.3', '<0.0.4']]],
  ['^0.0', [['>=0.0.0', '<0.1.0']]],
  ['^0.x', [['>=0.0.0', '<1.0.0']]],
  ['^1.2.3-beta.2', [['>=1.2.3-beta.2', '<2.0.0']]],
  ['^0.0.3-beta', [['>=0.0.3-beta', '<0.0.4']]],
  ['~1', [['>=1.0.0', '<2.0.0']]],
  ['~1.2', [['>=1.2.0', '<1.3.0']]],
  ['~1.2.3-rc.1', [['>=1.2.3-rc.1', '<1.3.0']]],
  ['1.2.x || >=2.0.0 <2.1.0', [['>=1.2.0', '<1.3.0'], ['>=2.0.0', '<2.1.0']]],
  ['1.2.3 - 2.3', [['>=1.2.3', '<2.4.0']]],
  ['1.2 - 2.3.4', [['>=1.2.0', '<=2.3.4']]],
  ['*', [['>=0.0.0']]],
  ['', [['>=0.0.0']]],
  ['>1.2', [['>=1.3.0']]],
  ['<=1.2', [['<1.3.0']]],
  ['<1', [['<1.0.0']]],
  ['>*', [['<0.0.0']]],
  ['>= 1.2.3  <  2', [['>=1.2.3', '<2.0.0']]],
  ['=v1.2.3+build.5', [['=1.2.3']]],
  ['1.2.3-2.3.4', [['=1.2.3-2.3.4']]],
  ['1.2.3 ||', [['=1.2.3'], ['>=0.0.0']]],
  ['1.x 1.2.x', [['>=1.0.0', '<2.0.0', '>=1.2.0', '<1.3.0']]],
  ['>=1.0.0 >=1.0.0', [['>=1.0.0', '>=1.0.0']]],
  ['>1.2.3 <=2.0.0-rc.1', [['>1.2.3', '<=2.0.0-rc.1']]],
];

test('parseRange', () => {
  const wrong = [];
  for (const [range, expected] of PARSED) {
    let got;
    try {
      got = parseRange(range);
    } catch (error) {
      got = `throws ${error && error.name}`;
    }
    try {
      assert.deepEqual(got, expected);
    } catch {
      wrong.push(`parseRange(${JSON.stringify(range)}) = ${JSON.stringify(got)}, expected ${JSON.stringify(expected)}`);
    }
  }
  assert.deepEqual(wrong, []);
});

const INVALID = [
  '>=1.2.3 <', '1.2.3.4', '>>1.2.3', '=>1.2.3', '^~1.2.3', '01.2.3', '1.x.3', '*.2', '1.2-beta',
  '1.2.x-beta', '1.2.3 - 2.3.4 - 3', '>=1.2.3 - 2', '1.2.3 -', 'abc', '1.2.3 | 2.0.0', '1.2.3-',
  '1.2.3-01', 'v', 'v*', '1.2.3 -2.0.0', 'x.1',
];

test('invalid ranges throw TypeError everywhere', () => {
  const wrong = [];
  for (const range of [...INVALID, null, 42, undefined, ['1.2.3']]) {
    for (const [name, call] of [
      ['parseRange', () => parseRange(range)],
      ['satisfies', () => satisfies('1.2.3', range)],
      ['satisfies (bad version)', () => satisfies('nonsense', range)],
      ['maxSatisfying', () => maxSatisfying(['1.2.3'], range)],
      ['maxSatisfying (empty)', () => maxSatisfying([], range)],
    ]) {
      let outcome = 'returned';
      try {
        call();
      } catch (error) {
        outcome = error instanceof TypeError ? 'TypeError' : `threw ${error && error.name}`;
      }
      if (outcome !== 'TypeError') wrong.push(`${name}(${JSON.stringify(range)}) ${outcome}`);
    }
  }
  assert.deepEqual(wrong, []);
});

test('maxSatisfying', () => {
  assert.equal(maxSatisfying(['1.2.3', '1.2.4', '1.3.0', '2.0.0'], '~1.2.0'), '1.2.4');
  assert.equal(maxSatisfying(['v1.2.3', '1.2.4+b', 'nonsense', 42, null, '1.2.5-beta'], '1.2.x'), '1.2.4+b');
  assert.equal(maxSatisfying(['1.2.3+a', ' 1.2.3', '1.2.3+b'], '1.2.3'), '1.2.3+a');
  assert.equal(maxSatisfying(['1.0.0', 'v1.0.0'], '*'), '1.0.0');
  assert.equal(maxSatisfying(['v1.0.0', '1.0.0'], '*'), 'v1.0.0');
  assert.equal(maxSatisfying(['2.0.0', '3.0.0'], '^1.0.0'), null);
  assert.equal(maxSatisfying([], '*'), null);
  assert.equal(maxSatisfying(['1.0.0-rc.1', '1.0.0-rc.2', '0.9.0'], '>=1.0.0-rc.0'), '1.0.0-rc.2');
  assert.equal(maxSatisfying(['1.0.0-rc.1', '0.9.0'], '*'), '0.9.0');
  assert.equal(maxSatisfying(['1.2.3-beta.9', '1.2.3-beta.10', '1.2.2'], '^1.2.3-beta.1 || 1.2.2'), '1.2.3-beta.10');
  assert.throws(() => maxSatisfying('1.0.0', '*'), TypeError);
  assert.throws(() => maxSatisfying(null, '*'), TypeError);
});
"""


def verify(ctx):
    ctx.write("test/hidden.test.js", HIDDEN)
    ctx.passes(["node", "--test"], timeout=120)
