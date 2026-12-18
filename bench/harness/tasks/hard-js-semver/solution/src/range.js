'use strict';

/**
 * Version ranges (SPEC.md, sections 3 to 6).
 */

const { parseVersion, compareVersions, formatVersion } = require('./version');

const OPERATOR = /^(<=|>=|<|>|=|~|\^)/;
const OPERATOR_ONLY = /^(<=|>=|<|>|=|~|\^)$/;
const WILDCARD = /^[xX*]$/;
const NUMBER = /^(0|[1-9][0-9]*)$/;
const WHITESPACE = /[ \t]+/;
const OUTER_WHITESPACE = /^[ \t]+|[ \t]+$/g;
const HYPHEN = /[ \t]-[ \t]/;
const HYPHEN_RANGE = /^([^ \t]+)[ \t]+-[ \t]+([^ \t]+)$/;

function invalid(range, reason) {
  return new TypeError(`Invalid range ${JSON.stringify(range)}: ${reason}`);
}

function version(major, minor, patch, prerelease = []) {
  return { major, minor, patch, prerelease, build: [] };
}

const ANY = () => [['>=', version(0, 0, 0)]];
const NONE = () => [['<', version(0, 0, 0)]];

/**
 * A partial version: `parts` holds the three numbers, `null` for a wildcard or a missing part;
 * `full` is the version when all three are numbers.
 */
function parsePartial(text, range) {
  const full = parseVersion(text);
  if (full) return { parts: [full.major, full.minor, full.patch], full };
  let body = text;
  const hasV = body.startsWith('v');
  if (hasV) body = body.slice(1);
  const parts = body.split('.');
  if (parts.length > 3) throw invalid(range, `${text} has too many parts`);
  const values = [];
  let wildcard = false;
  for (const part of parts) {
    if (WILDCARD.test(part)) {
      wildcard = true;
      values.push(null);
    } else if (!wildcard && NUMBER.test(part) && Number(part) <= Number.MAX_SAFE_INTEGER) {
      values.push(Number(part));
    } else {
      throw invalid(range, `${text} is not a version`);
    }
  }
  if (hasV && values[0] === null) throw invalid(range, `${text} is not a version`);
  while (values.length < 3) values.push(null);
  if (values[2] !== null) throw invalid(range, `${text} is not a version`);
  return { parts: values, full: null };
}

/** The primitive comparators `[operator, version]` a comparator stands for (SPEC.md section 4). */
function expand(operator, partial) {
  const [M, m, p] = partial.parts;
  const full = partial.full && version(M, m, p, partial.full.prerelease);
  switch (operator) {
    case '':
    case '=':
      if (full) return [['=', full]];
      if (M === null) return ANY();
      if (m === null) return [['>=', version(M, 0, 0)], ['<', version(M + 1, 0, 0)]];
      return [['>=', version(M, m, 0)], ['<', version(M, m + 1, 0)]];
    case '>=':
      if (full) return [['>=', full]];
      if (M === null) return ANY();
      return [['>=', version(M, m === null ? 0 : m, 0)]];
    case '>':
      if (full) return [['>', full]];
      if (M === null) return NONE();
      if (m === null) return [['>=', version(M + 1, 0, 0)]];
      return [['>=', version(M, m + 1, 0)]];
    case '<':
      if (full) return [['<', full]];
      if (M === null) return NONE();
      return [['<', version(M, m === null ? 0 : m, 0)]];
    case '<=':
      if (full) return [['<=', full]];
      if (M === null) return ANY();
      if (m === null) return [['<', version(M + 1, 0, 0)]];
      return [['<', version(M, m + 1, 0)]];
    case '~':
      if (M === null) return ANY();
      if (m === null) return [['>=', version(M, 0, 0)], ['<', version(M + 1, 0, 0)]];
      return [['>=', full || version(M, m, 0)], ['<', version(M, m + 1, 0)]];
    case '^': {
      if (M === null) return ANY();
      if (m === null) return [['>=', version(M, 0, 0)], ['<', version(M + 1, 0, 0)]];
      const lower = full || version(M, m, 0);
      if (M > 0) return [['>=', lower], ['<', version(M + 1, 0, 0)]];
      if (p === null || m > 0) return [['>=', lower], ['<', version(0, m + 1, 0)]];
      return [['>=', lower], ['<', version(0, 0, p + 1)]];
    }
    default:
      throw new Error(`unknown operator ${operator}`);
  }
}

function parseSet(text, range) {
  const set = text.replace(OUTER_WHITESPACE, '');
  if (set === '') return ANY();
  if (HYPHEN.test(set)) {
    const match = HYPHEN_RANGE.exec(set);
    if (!match) throw invalid(range, 'a hyphen range must be "A - B"');
    return [...expand('>=', parsePartial(match[1], range)), ...expand('<=', parsePartial(match[2], range))];
  }
  const tokens = set.split(WHITESPACE);
  const comparators = [];
  for (let i = 0; i < tokens.length; i++) {
    let operator;
    let rest;
    if (OPERATOR_ONLY.test(tokens[i])) {
      operator = tokens[i];
      rest = tokens[i + 1];
      i += 1;
      if (rest === undefined) throw invalid(range, `${operator} needs a version`);
    } else {
      const match = OPERATOR.exec(tokens[i]);
      operator = match ? match[1] : '';
      rest = tokens[i].slice(operator.length);
    }
    comparators.push(...expand(operator, parsePartial(rest, range)));
  }
  return comparators;
}

function parse(range) {
  if (typeof range !== 'string') throw new TypeError('A range must be a string');
  return range.split('||').map((set) => parseSet(set, range));
}

function testComparator(subject, [operator, bound]) {
  const order = compareVersions(subject, bound);
  switch (operator) {
    case '<': return order < 0;
    case '<=': return order <= 0;
    case '>': return order > 0;
    case '>=': return order >= 0;
    default: return order === 0;
  }
}

function testSet(subject, set) {
  if (!set.every((comparator) => testComparator(subject, comparator))) return false;
  if (subject.prerelease.length === 0) return true;
  return set.some(([, bound]) => bound.prerelease.length > 0
    && bound.major === subject.major && bound.minor === subject.minor && bound.patch === subject.patch);
}

/**
 * The primitive comparators of `range`: one array of strings per set, in the order of the range
 * (SPEC.md section 6).
 *
 * @param {string} range
 * @returns {string[][]}
 * @throws {TypeError} when `range` is not a string or not a valid range.
 */
function parseRange(range) {
  return parse(range).map((set) => set.map(([operator, bound]) => operator + formatVersion(bound)));
}

/**
 * Whether `version` satisfies `range` (SPEC.md sections 5 and 6).
 *
 * @param {unknown} version
 * @param {string} range
 * @returns {boolean} `false` when `version` is not a valid version.
 * @throws {TypeError} when `range` is not a string or not a valid range.
 */
function satisfies(version, range) {
  const sets = parse(range);
  const subject = parseVersion(version);
  return subject !== null && sets.some((set) => testSet(subject, set));
}

/**
 * The element of `versions` with the highest precedence that satisfies `range`, as it is in the
 * array; `null` when none does (SPEC.md section 6).
 *
 * @param {unknown[]} versions
 * @param {string} range
 * @returns {unknown | null}
 * @throws {TypeError} when `range` is not a string or not a valid range, or `versions` is not an array.
 */
function maxSatisfying(versions, range) {
  const sets = parse(range);
  if (!Array.isArray(versions)) throw new TypeError('versions must be an array');
  let best = null;
  let bestVersion = null;
  for (const item of versions) {
    const subject = parseVersion(item);
    if (subject === null || !sets.some((set) => testSet(subject, set))) continue;
    if (bestVersion === null || compareVersions(subject, bestVersion) > 0) {
      best = item;
      bestVersion = subject;
    }
  }
  return best;
}

module.exports = { parseRange, satisfies, maxSatisfying };
