// Protocol smoke tests only; no browser, build, CLI or performance benchmark.
// Run with the repository build.sh Node-test case.
import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { createRequire } from 'node:module';
import { createConnection } from 'node:net';
import { once } from 'node:events';
import { createConversationFixture, startFixture } from './jcef-conversation-fixture.mjs';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const { WebSocket } = createRequire(resolve(root, 'backend/package.json'))('ws');

async function connectFixture(t, options = {}) {
  const dist = await mkdtemp(join(tmpdir(), 'jcef-conversation-fixture-'));
  await writeFile(join(dist, 'index.html'), '<!doctype html><title>Protocol fixture</title>');
  const fixture = await startFixture({ dist, ...options });
  const socket = new WebSocket(fixture.origin.replace('http:', 'ws:') + '/ws');
  const messages = [];
  const checks = new Set();
  socket.on('message', raw => {
    messages.push(JSON.parse(String(raw)));
    for (const check of [...checks]) check();
  });
  t.after(async () => {
    socket.terminate();
    await fixture.shutdown();
    // Never remove a path outside this test's freshly allocated temp directory.
    assert.equal(resolve(dirname(dist)), resolve(tmpdir()));
    assert.ok(basename(dist).startsWith('jcef-conversation-fixture-'));
    await rm(dist, { recursive: true, force: true });
  });
  await once(socket, 'open');
  const waitFor = (predicate, from = 0) => new Promise((resolveMessage, reject) => {
    const check = () => {
      const found = messages.slice(from).find(predicate);
      if (!found) return;
      clearTimeout(timer); checks.delete(check); resolveMessage(found);
    };
    const timer = setTimeout(() => { checks.delete(check); reject(new Error('Fixture response timed out')); }, 5000);
    checks.add(check);
    check();
  });
  let seq = 0;
  const request = async (type, payload = {}) => {
    const requestId = `fixture-test-${++seq}`;
    const from = messages.length;
    socket.send(JSON.stringify({ type, requestId, payload }));
    const ack = await waitFor(message => message.requestId === requestId, from);
    return { ack, events: messages.slice(from) };
  };
  const load = extra => request('LOAD_SESSION', { sessionId: fixture.sessionId, workingDir: fixture.workingDir, ...extra });
  return { fixture, socket, messages, waitFor, request, load };
}

test('fixtures contain exactly 100/1000/10000 original-shaped entries with unique IDs and matching tool results', () => {
  for (const size of [100, 1000, 10000]) {
    const messages = createConversationFixture(size);
    assert.equal(messages.length, size);
    assert.equal(new Set(messages.map(message => message.uuid)).size, size);
    const tools = new Set(messages.flatMap(message => Array.isArray(message.message?.content)
      ? message.message.content.filter(block => block.type === 'tool_use').map(block => block.id) : []));
    const results = messages.flatMap(message => Array.isArray(message.message?.content)
      ? message.message.content.filter(block => block.type === 'tool_result') : []);
    assert.equal(results.length, size / 5);
    assert.ok(results.every(result => tools.has(result.tool_use_id)));
    assert.ok(messages.some(message => message.type === 'file-history-snapshot'));
  }
});

test('startup comparisons can use fresh synthetic pairing values without changing fixture data', async t => {
  const {fixture} = await connectFixture(t, {token: 'trial-local-token', pairCode: 'trial-local-pair'});
  assert.equal(new URL(fixture.url()).searchParams.get('pair'), 'trial-local-pair');
  const response = await fetch(`${fixture.origin}/pair`, {method: 'POST', body: JSON.stringify({code: 'trial-local-pair'})});
  assert.equal(response.status, 200);
  assert.deepEqual(await response.json(), {token: 'trial-local-token'});
  assert.equal(fixture.stats().entryCount, 100);
});

test('shutdown releases active HTTP bodies, partial headers and both WebSocket paths', { timeout: 5000 }, async t => {
  const { fixture, socket } = await connectFixture(t);
  const logs = new WebSocket(fixture.origin.replace('http:', 'ws:') + '/logs');
  t.after(() => logs.terminate());
  await once(logs, 'open');
  const openHttp = async () => {
    const client = createConnection({ host: '127.0.0.1', port: fixture.port });
    t.after(() => client.destroy());
    await once(client, 'connect');
    // A forced server close may reset an unfinished request on Windows.
    client.on('error', () => {});
    return client;
  };
  const body = await openHttp();
  const response = once(body, 'data');
  body.write('POST /pair HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 100000\r\n\r\n{');
  assert.match(String((await response)[0]), /HTTP\/1\.1 200/);
  const header = await openHttp();
  header.write('GET / HTTP/1.1\r\nHost: 127.0.0.1\r\n');
  const closed = [socket, logs, body, header].map(client => new Promise(resolveClosed => client.once('close', resolveClosed)));
  const waiting = assert.rejects(fixture.waitForClient(), /Fixture closed/);
  // Concurrent callers must await the same cleanup, and later calls stay safe.
  await Promise.all([fixture.shutdown(), fixture.shutdown(), waiting, ...closed]);
  await fixture.shutdown();
  assert.equal(fixture.stats().connectedClients, 0);
  assert.equal(body.destroyed, true);
  assert.equal(header.destroyed, true);
  assert.equal(socket.readyState, WebSocket.CLOSED);
  assert.equal(logs.readyState, WebSocket.CLOSED);
});

test('pagination disabled sends all 10000 source entries when LOAD_SESSION omits limit', async t => {
  const { fixture, request, load } = await connectFixture(t, { entryCount: 10000, chatPagination: false });
  const settings = await request('GET_SETTINGS');
  assert.equal(settings.ack.payload.settings.chatPagination, false);
  const listed = await request('GET_SESSIONS');
  assert.equal(listed.ack.payload.sessions[0].sessionId, fixture.sessionId);
  assert.equal(listed.ack.payload.sessions[0].messageCount, 10000);
  const response = await load();
  assert.equal(response.ack.type, 'ACK');
  const loaded = response.events.find(message => message.type === 'SESSION_LOADED').payload;
  assert.equal(loaded.messages.length, 10000);
  assert.equal(loaded.messages[0].uuid, 'fixture-10000-00000');
  assert.equal(loaded.messages.at(-1).uuid, 'fixture-10000-09999');
  assert.equal(loaded.oldestUuid, loaded.messages[0].uuid);
  assert.equal(loaded.hasMore, false);
  assert.equal(loaded.prepend, false);
  assert.equal(fixture.stats().loads.at(-1).sourceEntries, 10000);
  await fixture.waitForClient();
});

test('explicit UI unpaged limit sends all 10000 entries while paging defaults to 50 and respects cursors', async t => {
  const { fixture, request, load } = await connectFixture(t, { entryCount: 10000, chatPagination: true });
  let response = await load({ limit: 1_000_000 });
  assert.equal(response.events.find(message => message.type === 'SESSION_LOADED').payload.messages.length, 10000);
  response = await load();
  const newest = response.events.find(message => message.type === 'SESSION_LOADED').payload;
  assert.equal(newest.messages.length, 50);
  assert.equal(newest.hasMore, true);
  response = await request('LOAD_OLDER_MESSAGES', { sessionId: fixture.sessionId, workingDir: fixture.workingDir,
    beforeUuid: newest.oldestUuid, limit: 30 });
  const older = response.events.find(message => message.type === 'SESSION_LOADED').payload;
  assert.equal(older.messages.length, 30);
  assert.equal(older.prepend, true);
  assert.equal(older.messages.at(-1).uuid, 'fixture-10000-09949');
  assert.ok(!older.messages.some(message => newest.messages.some(next => next.uuid === message.uuid)));
});

test('setHistory broadcasts the entire replacement and stream emits exactly 40/100 normal CLI deltas', async t => {
  const { fixture, messages, waitFor, load } = await connectFixture(t);
  await load();
  const beforeReplace = messages.length;
  fixture.setHistory(1000);
  const replaced = await waitFor(message => message.type === 'SESSION_LOADED', beforeReplace);
  assert.equal(replaced.payload.messages.length, 1000);
  assert.equal(replaced.payload.hasMore, false);
  for (const deltaCount of [40, 100]) {
    const from = messages.length;
    const streamed = await fixture.stream({ deltaCount, intervalMs: 0 });
    await waitFor(message => message.type === 'CLI_EVENT' && message.payload.type === 'result', from);
    const emitted = messages.slice(from);
    assert.equal(emitted.filter(message => message.type === 'USER_MESSAGE_BROADCAST').length, 1);
    const deltas = emitted.filter(message => message.type === 'CLI_EVENT'
      && message.payload.type === 'stream_event' && message.payload.event.type === 'content_block_delta');
    assert.equal(deltas.length, deltaCount);
    const text = deltas.map(message => message.payload.event.delta.text).join('');
    assert.equal(text, streamed.text);
    assert.ok(text.includes(streamed.lastMarker));
    const assistant = emitted.find(message => message.type === 'CLI_EVENT' && message.payload.type === 'assistant');
    assert.equal(assistant.payload.message.content[0].text, text);
    assert.equal(streamed.sent.length, deltaCount);
    assert.equal(emitted.at(-1).payload.type, 'result');
  }
});
