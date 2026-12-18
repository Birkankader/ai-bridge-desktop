'use strict';

const defaults = require('../config/default.json');

function load(env = process.env) {
  return {
    port: Number(env.PORT || defaults.port || 3000),
    host: env.HOST || defaults.host,
    maxNotes: defaults.maxNotes,
    requestTimeoutMs: defaults.requestTimeoutMs,
  };
}

module.exports = { load };
