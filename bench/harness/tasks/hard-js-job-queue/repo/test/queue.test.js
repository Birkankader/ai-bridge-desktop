'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const { JobQueue, ManualScheduler, CancelledError } = require('../src');

function deferred() {
  let resolve;
  let reject;
  const promise = new Promise((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

test('runs jobs and resolves their results', async () => {
  const queue = new JobQueue({ scheduler: new ManualScheduler() });
  const a = queue.add(async () => 1);
  const b = queue.add(() => 2);
  assert.deepEqual(await Promise.all([a.result, b.result]), [1, 2]);
  await queue.drain();
  assert.equal(a.state, 'completed');
  assert.equal(b.attempts, 1);
});

test('respects the concurrency limit and starts jobs in order', async () => {
  const scheduler = new ManualScheduler();
  const queue = new JobQueue({ concurrency: 2, scheduler });
  const gates = [deferred(), deferred(), deferred(), deferred()];
  const started = [];
  gates.forEach((gate, i) => queue.add(() => {
    started.push(i);
    return gate.promise;
  }));
  await scheduler.flush();
  assert.deepEqual(started, [0, 1]);
  gates[1].resolve();
  await scheduler.flush();
  assert.deepEqual(started, [0, 1, 2]);
  gates[0].resolve();
  gates[2].resolve();
  await scheduler.flush();
  assert.deepEqual(started, [0, 1, 2, 3]);
  gates[3].resolve();
  await queue.drain();
});

test('drain waits for running jobs', async () => {
  const scheduler = new ManualScheduler();
  const queue = new JobQueue({ scheduler });
  const gate = deferred();
  queue.add(() => gate.promise);
  let drained = false;
  queue.drain().then(() => {
    drained = true;
  });
  await scheduler.flush();
  assert.equal(drained, false);
  gate.resolve();
  await scheduler.flush();
  assert.equal(drained, true);
});

test('retries a failing job with exponential backoff', async () => {
  const scheduler = new ManualScheduler();
  const queue = new JobQueue({ retries: 3, backoff: { base: 100, factor: 2 }, scheduler });
  const times = [];
  const job = queue.add(async (signal, attempt) => {
    times.push(scheduler.now());
    if (attempt < 3) throw new Error(`attempt ${attempt}`);
    return 'done';
  });
  await scheduler.advance(1000);
  assert.equal(await job.result, 'done');
  assert.deepEqual(times, [0, 100, 300]);
  assert.equal(job.attempts, 3);
});

test('fails for good when the retries run out', async () => {
  const scheduler = new ManualScheduler();
  const queue = new JobQueue({ retries: 1, scheduler });
  const events = [];
  queue.on('retrying', (job, error, delay) => events.push(['retrying', error.message, delay]));
  queue.on('failed', (job, error) => events.push(['failed', error.message]));
  const job = queue.add(async (signal, attempt) => {
    throw new Error(`boom ${attempt}`);
  });
  await scheduler.advance(500);
  await assert.rejects(job.result, /boom 2/);
  assert.equal(job.state, 'failed');
  assert.deepEqual(events, [['retrying', 'boom 1', 100], ['failed', 'boom 2']]);
});

test('a cancelled waiting job never runs', async () => {
  const scheduler = new ManualScheduler();
  const queue = new JobQueue({ scheduler });
  const gate = deferred();
  queue.add(() => gate.promise);
  let ran = false;
  const job = queue.add(() => {
    ran = true;
  });
  assert.equal(queue.cancel(job.id, 'not needed'), true);
  assert.equal(queue.cancel(job.id), false);
  await assert.rejects(job.result, (error) => error instanceof CancelledError && error.reason === 'not needed');
  gate.resolve();
  await queue.drain();
  assert.equal(ran, false);
  assert.equal(job.state, 'cancelled');
});

test('a running job sees its signal and its late value is ignored', async () => {
  const scheduler = new ManualScheduler();
  const queue = new JobQueue({ scheduler });
  const completed = [];
  queue.on('completed', (job) => completed.push(job.id));
  const job = queue.add((signal) => new Promise((resolve) => signal.onCancel(() => resolve('stopped'))));
  await scheduler.flush();
  assert.equal(job.state, 'running');
  queue.cancel(job.id);
  await assert.rejects(job.result, CancelledError);
  await queue.drain();
  assert.equal(job.state, 'cancelled');
  assert.deepEqual(completed, []);
});

test('emits added, active and completed in order', async () => {
  const scheduler = new ManualScheduler();
  const queue = new JobQueue({ scheduler });
  const events = [];
  for (const name of ['added', 'active', 'completed', 'failed', 'cancelled']) {
    queue.on(name, (job) => events.push(`${name}:${job.id}`));
  }
  queue.add(() => 'x', { id: 'report' });
  await queue.drain();
  assert.deepEqual(events, ['added:report', 'active:report', 'completed:report']);
});

test('drain on an idle queue resolves at once', async () => {
  const queue = new JobQueue({ scheduler: new ManualScheduler() });
  await queue.drain();
});
