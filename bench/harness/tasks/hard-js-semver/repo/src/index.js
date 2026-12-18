'use strict';

const { parseVersion, compareVersions, formatVersion } = require('./version');
const { parseRange, satisfies, maxSatisfying } = require('./range');

module.exports = {
  parseVersion,
  compareVersions,
  formatVersion,
  parseRange,
  satisfies,
  maxSatisfying,
};
