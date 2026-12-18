'use strict';

const http = require('node:http');
const { load } = require('./config');
const { RETRY_AFTER_MS } = require('./limits');

const config = load();
const notes = [];

const server = http.createServer((req, res) => {
  if (req.url === '/health') {
    res.end('ok');
    return;
  }
  if (notes.length >= config.maxNotes) {
    res.writeHead(429, { 'Retry-After': String(RETRY_AFTER_MS / 1000) });
    res.end();
    return;
  }
  res.end(JSON.stringify(notes));
});

if (require.main === module) {
  server.listen(config.port, config.host, () => {
    console.log(`notes-api listening on http://localhost:${config.port}`);
  });
}

module.exports = { server };
