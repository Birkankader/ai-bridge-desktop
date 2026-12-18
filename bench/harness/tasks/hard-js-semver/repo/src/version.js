'use strict';

/**
 * Versions: parsing, normal form and precedence (SPEC.md, sections 1 and 2).
 */

const IDENTIFIER = /^[0-9A-Za-z-]+$/;
const DIGITS = /^[0-9]+$/;
const OUTER_WHITESPACE = /^[ \t]+|[ \t]+$/g;

/**
 * @typedef {object} Version
 * @property {number} major
 * @property {number} minor
 * @property {number} patch
 * @property {string[]} prerelease The prerelease identifiers; empty when there is no prerelease.
 * @property {string[]} build The build identifiers; empty when there is no build metadata.
 */

/** Whether `text` is a version number: decimal, no leading zeros, a safe integer. */
function isNumber(text) {
  return DIGITS.test(text) && (text === '0' || text[0] !== '0') && Number(text) <= Number.MAX_SAFE_INTEGER;
}

/** Whether `text` is a valid prerelease identifier. */
function isPrereleaseIdentifier(text) {
  if (!IDENTIFIER.test(text)) return false;
  return !DIGITS.test(text) || text === '0' || text[0] !== '0';
}

/**
 * Parse a version (SPEC.md section 1).
 *
 * @param {unknown} text
 * @returns {Version | null} The version, or `null` when `text` is not a string or not a version.
 */
function parseVersion(text) {
  if (typeof text !== 'string') return null;
  let rest = text.replace(OUTER_WHITESPACE, '');
  if (rest.startsWith('v')) rest = rest.slice(1);

  let build = [];
  const plus = rest.indexOf('+');
  if (plus !== -1) {
    build = rest.slice(plus + 1).split('.');
    rest = rest.slice(0, plus);
    if (!build.every((id) => IDENTIFIER.test(id))) return null;
  }

  let prerelease = [];
  const dash = rest.indexOf('-');
  if (dash !== -1) {
    prerelease = rest.slice(dash + 1).split('.');
    rest = rest.slice(0, dash);
    if (!prerelease.every(isPrereleaseIdentifier)) return null;
  }

  const parts = rest.split('.');
  if (parts.length !== 3 || !parts.every(isNumber)) return null;
  return {
    major: Number(parts[0]),
    minor: Number(parts[1]),
    patch: Number(parts[2]),
    prerelease,
    build,
  };
}

/**
 * Compare two prerelease identifiers (SPEC.md section 2, rule 3).
 * @returns {-1 | 0 | 1}
 */
function compareIdentifiers(a, b) {
  const aNumeric = DIGITS.test(a);
  const bNumeric = DIGITS.test(b);
  if (aNumeric && bNumeric) {
    // No leading zeros, so a longer number is a larger one; this works beyond safe integers.
    if (a.length !== b.length) return a.length < b.length ? -1 : 1;
  } else if (aNumeric) {
    return -1;
  } else if (bNumeric) {
    return 1;
  }
  if (a === b) return 0;
  return a < b ? -1 : 1;
}

function toVersion(value) {
  if (typeof value !== 'string') return value;
  const version = parseVersion(value);
  if (!version) throw new TypeError(`Invalid version: ${JSON.stringify(value)}`);
  return version;
}

/**
 * Compare two versions by precedence (SPEC.md section 2). Build metadata is ignored.
 *
 * @param {Version | string} a
 * @param {Version | string} b
 * @returns {-1 | 0 | 1} -1 when `a` is lower, 1 when it is higher, 0 when they have the same precedence.
 * @throws {TypeError} when a string argument is not a valid version.
 */
function compareVersions(a, b) {
  const x = toVersion(a);
  const y = toVersion(b);
  for (const key of ['major', 'minor', 'patch']) {
    if (x[key] !== y[key]) return x[key] < y[key] ? -1 : 1;
  }
  const xPre = x.prerelease;
  const yPre = y.prerelease;
  if (xPre.length === 0 || yPre.length === 0) {
    if (xPre.length === yPre.length) return 0;
    return xPre.length === 0 ? 1 : -1;
  }
  const shared = Math.min(xPre.length, yPre.length);
  for (let i = 0; i < shared; i++) {
    const order = compareIdentifiers(xPre[i], yPre[i]);
    if (order !== 0) return order;
  }
  if (xPre.length === yPre.length) return 0;
  return xPre.length < yPre.length ? -1 : 1;
}

/**
 * The normal form of a version: `MAJOR.MINOR.PATCH`, then `-PRERELEASE` when it has one. No `v`, no
 * build metadata.
 *
 * @param {Version} version
 * @returns {string}
 */
function formatVersion(version) {
  const core = `${version.major}.${version.minor}.${version.patch}`;
  return version.prerelease.length > 0 ? `${core}-${version.prerelease.join('.')}` : core;
}

module.exports = { parseVersion, compareVersions, compareIdentifiers, formatVersion };
