HIDDEN = r"""
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const { JobQueue, ManualScheduler, CancelSource, CancelledError } = require('../src');

function deferred() {
  let resolve;
  let reject;
  const promise = new Promise((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

// Follows a promise without awaiting it, so a test never hangs on one that does not settle.
function track(promise) {
  const state = { settled: false, rejected: false, value: undefined, error: undefined };
  promise.then(
    (value) => Object.assign(state, { settled: true, value }),
    (error) => Object.assign(state, { settled: true, rejected: true, error }),
  );
  return state;
}

function record(queue, names) {
  const events = [];
  for (const name of names) queue.on(name, (job) => events.push(`${name}:${job.id}`));
  return events;
}

// ---- drain() and retries -------------------------------------------------------------------

test('drain does not resolve while a retry is scheduled', async () => {
  const scheduler = new ManualScheduler();
  const queue = new JobQueue({ retries: 2, scheduler });
  const job = queue.add(async (signal, attempt) => {
    if (attempt === 1) throw new Error('flaky');
    return 'ok';
  });
  const drained = track(queue.drain());
  await scheduler.flush();
  assert.equal(job.state, 'retrying');
  assert.equal(drained.settled, false, 'drain resolved while the job waited for its retry');
  await scheduler.advance(99);
  assert.equal(drained.settled, false, 'drain resolved before the retry ran');
  await scheduler.advance(1);
  assert.equal(job.state, 'completed');
  assert.equal(drained.settled, true, 'drain did not resolve after the retry completed');
  assert.equal(await job.result, 'ok');
});

test('drain waits for every retry of several jobs', async () => {
  const scheduler = new ManualScheduler();
  const queue = new JobQueue({ concurrency: 2, retries: 3, backoff: { base: 10, factor: 10 }, scheduler });
  const failuresLeft = { a: 2, b: 0, c: 1 };
  const jobs = ['a', 'b', 'c'].map((id) => queue.add(async () => {
    if (failuresLeft[id]-- > 0) throw new Error(`${id} failed`);
    return id.toUpperCase();
  }, { id }));
  const drained = track(queue.drain());
  await scheduler.advance(10);
  assert.equal(drained.settled, false, 'drain resolved while a was waiting for its second retry');
  await scheduler.advance(99);
  assert.equal(drained.settled, false);
  await scheduler.advance(1);
  assert.equal(drained.settled, true);
  assert.deepEqual(jobs.map((job) => [job.state, job.attempts]), [['completed', 3], ['completed', 1], ['completed', 2]]);
  assert.deepEqual(await Promise.all(jobs.map((job) => job.result)), ['A', 'B', 'C']);
});

test('a job waiting for a retry frees its place and goes to the end of the queue', async () => {
  const scheduler = new ManualScheduler();
  const queue = new JobQueue({ concurrency: 1, retries: 1, scheduler });
  const started = [];
  const gate = deferred();
  queue.add(async (signal, attempt) => {
    started.push(`flaky#${attempt}@${scheduler.now()}`);
    if (attempt === 1) throw new Error('once');
    return 'fine';
  }, { id: 'flaky' });
  queue.add(() => {
    started.push(`slow@${scheduler.now()}`);
    return gate.promise;
  }, { id: 'slow' });
  await scheduler.advance(150);
  assert.deepEqual(started, ['flaky#1@0', 'slow@0']);
  gate.resolve();
  await scheduler.flush();
  assert.deepEqual(started, ['flaky#1@0', 'slow@0', 'flaky#2@150']);
  await queue.drain();
});

// ---- cancellation and retries --------------------------------------------------------------

test('a job cancelled while running is not retried after its function rejects', async () => {
  const scheduler = new ManualScheduler();
  const queue = new JobQueue({ retries: 3, scheduler });
  const events = record(queue, ['retrying', 'failed', 'completed', 'cancelled']);
  let calls = 0;
  const job = queue.add((signal) => {
    calls += 1;
    return new Promise((resolve, reject) => signal.onCancel(() => reject(new Error('stopped by the signal'))));
  });
  await scheduler.flush();
  assert.equal(job.state, 'running');
  assert.equal(queue.cancel(job.id, 'user'), true);
  await scheduler.flush();
  const drained = track(queue.drain());
  await scheduler.advance(60000);
  assert.equal(calls, 1, 'the cancelled job ran again');
  assert.equal(job.attempts, 1);
  assert.equal(job.state, 'cancelled');
  assert.deepEqual(events, [`cancelled:${job.id}`]);
  assert.equal(drained.settled, true);
  await assert.rejects(job.result, (error) => error instanceof CancelledError && error.reason === 'user');
});

test('a cancelled job whose function throws later does not fail', async () => {
  const scheduler = new ManualScheduler();
  const queue = new JobQueue({ scheduler });
  const events = record(queue, ['retrying', 'failed', 'completed', 'cancelled']);
  const gate = deferred();
  const job = queue.add(() => gate.promise);
  await scheduler.flush();
  queue.cancel(job.id);
  gate.reject(new Error('late failure'));
  await scheduler.advance(1000);
  assert.equal(job.state, 'cancelled');
  assert.deepEqual(events, [`cancelled:${job.id}`]);
  await assert.rejects(job.result, CancelledError);
});

test('a job cancelled while waiting for a retry never runs again', async () => {
  const scheduler = new ManualScheduler();
  const queue = new JobQueue({ retries: 2, backoff: { base: 1000 }, scheduler });
  const events = record(queue, ['retrying', 'failed', 'completed', 'cancelled']);
  let calls = 0;
  const job = queue.add(async () => {
    calls += 1;
    throw new Error('down');
  });
  await scheduler.advance(10);
  assert.equal(job.state, 'retrying');
  assert.equal(queue.cancel(job.id), true);
  const drained = track(queue.drain());
  await scheduler.flush();
  assert.equal(drained.settled, true, 'drain did not resolve after the waiting job was cancelled');
  await scheduler.advance(10000);
  assert.equal(calls, 1, 'the cancelled job ran again when its retry was due');
  assert.equal(job.state, 'cancelled');
  assert.deepEqual(events, [`retrying:${job.id}`, `cancelled:${job.id}`]);
  await assert.rejects(job.result, CancelledError);
});

test('cancelling the signal given to add stops a pending retry', async () => {
  const scheduler = new ManualScheduler();
  const queue = new JobQueue({ scheduler });
  const source = new CancelSource();
  let calls = 0;
  const job = queue.add(async () => {
    calls += 1;
    throw new Error('down');
  }, { retries: 5, signal: source.signal });
  await scheduler.advance(50);
  assert.equal(job.state, 'retrying');
  source.cancel('shutdown');
  assert.equal(job.state, 'cancelled');
  const drained = track(queue.drain());
  await scheduler.advance(100000);
  assert.equal(drained.settled, true);
  assert.equal(calls, 1);
  await assert.rejects(job.result, (error) => error instanceof CancelledError && error.reason === 'shutdown');
});

// ---- listeners that throw ------------------------------------------------------------------

test('a throwing completed listener neither stalls the queue nor hides the error', async () => {
  const scheduler = new ManualScheduler();
  const queue = new JobQueue({ concurrency: 1, scheduler });
  const reports = [];
  const seen = [];
  queue.on('completed', () => {
    throw new Error('listener broke');
  });
  queue.on('completed', (job) => seen.push(job.id));
  queue.on('error', (report) => reports.push(report));
  const jobs = [1, 2, 3].map((n) => queue.add(async () => n * 10));
  const results = jobs.map((job) => track(job.result));
  const drained = track(queue.drain());
  await scheduler.advance(0);
  assert.deepEqual(results.map((result) => result.value), [10, 20, 30]);
  assert.deepEqual(jobs.map((job) => job.state), ['completed', 'completed', 'completed']);
  assert.equal(drained.settled, true, 'the queue stalled');
  assert.deepEqual(seen, ['job-1', 'job-2', 'job-3'], 'the other completed listener was not called');
  assert.equal(reports.length, 3);
  for (const report of reports) {
    assert.equal(report.event, 'completed');
    assert.equal(report.error.message, 'listener broke');
  }
});

test('throwing listeners of other events, and of error itself, are ignored', async () => {
  const scheduler = new ManualScheduler();
  const queue = new JobQueue({ retries: 1, scheduler });
  queue.on('active', () => {
    throw new Error('active broke');
  });
  queue.on('retrying', () => {
    throw new Error('retrying broke');
  });
  // No error listener yet: the exceptions are dropped and the job goes on.
  const job = queue.add(async (signal, attempt) => {
    if (attempt === 1) throw new Error('first');
    return 'second';
  });
  const result = track(job.result);
  await scheduler.advance(100);
  assert.equal(result.value, 'second');
  assert.equal(job.attempts, 2);

  const reports = [];
  queue.on('error', (report) => {
    reports.push(report.event);
    throw new Error('error listener broke');
  });
  queue.on('cancelled', () => {
    throw new Error('cancelled broke');
  });
  const gate = deferred();
  const blocker = queue.add(() => gate.promise);
  const waiting = queue.add(() => 'never');
  assert.equal(queue.cancel(waiting.id), true);
  assert.equal(waiting.state, 'cancelled');
  await assert.rejects(waiting.result, CancelledError);
  gate.resolve('done');
  const drained = track(queue.drain());
  await scheduler.flush();
  assert.equal(drained.settled, true);
  assert.equal(blocker.state, 'completed');
  assert.deepEqual(reports.sort(), ['active', 'cancelled']);
});
"""


def verify(ctx):
    ctx.check(ctx.tests_kept("test/queue.test.js", "test/parts.test.js"), "existing tests were changed or removed")
    ctx.write("test/hidden.test.js", HIDDEN)
    ctx.passes(["node", "--test"], timeout=120)
