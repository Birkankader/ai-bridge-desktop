'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const { createBackoff, ManualScheduler, CancelSource, CancelledError } = require('../src');

test('backoff grows by its factor up to its maximum', () => {
  const backoff = createBackoff({ base: 50, factor: 3, max: 1000 });
  assert.deepEqual([1, 2, 3, 4, 5].map((n) => backoff.delay(n)), [50, 150, 450, 1000, 1000]);
  assert.deepEqual([1, 2, 3].map((n) => createBackoff().delay(n)), [100, 200, 400]);
  assert.throws(() => createBackoff({ factor: 0.5 }), RangeError);
  assert.throws(() => backoff.delay(0), RangeError);
});

test('the manual scheduler runs timers in order of due time', async () => {
  const scheduler = new ManualScheduler(1000);
  const ran = [];
  scheduler.setTimer(() => ran.push(['b', scheduler.now()]), 20);
  scheduler.setTimer(() => ran.push(['a', scheduler.now()]), 10);
  scheduler.setTimer(() => ran.push(['c', scheduler.now()]), 20);
  const cancelled = scheduler.setTimer(() => ran.push(['never']), 5);
  cancelled.cancel();
  assert.equal(scheduler.pending, 3);
  await scheduler.advance(15);
  assert.deepEqual(ran, [['a', 1010]]);
  await scheduler.advance(100);
  assert.deepEqual(ran, [['a', 1010], ['b', 1020], ['c', 1020]]);
  assert.equal(scheduler.now(), 1115);
  assert.equal(scheduler.pending, 0);
});

test('a cancel source cancels its signal once', () => {
  const source = new CancelSource();
  const heard = [];
  source.signal.onCancel((reason) => heard.push(reason));
  assert.equal(source.cancel('stop'), true);
  assert.equal(source.cancel('again'), false);
  assert.deepEqual(heard, ['stop']);
  assert.throws(() => source.signal.throwIfCancelled(), CancelledError);
  source.signal.onCancel((reason) => heard.push(`late ${reason}`));
  assert.deepEqual(heard, ['stop', 'late stop']);
});
