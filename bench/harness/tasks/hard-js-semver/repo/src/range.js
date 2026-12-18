'use strict';

/**
 * Version ranges (SPEC.md, sections 3 to 6).
 */

/**
 * The primitive comparators of `range`: one array of strings per set, in the order of the range
 * (SPEC.md section 6).
 *
 * @param {string} range
 * @returns {string[][]}
 * @throws {TypeError} when `range` is not a string or not a valid range.
 */
function parseRange(range) {
  throw new Error('not implemented');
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
  throw new Error('not implemented');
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
  throw new Error('not implemented');
}

module.exports = { parseRange, satisfies, maxSatisfying };
