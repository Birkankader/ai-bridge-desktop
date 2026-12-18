'use strict';

const { Emitter } = require('./emitter');
const { WorkerPool } = require('./pool');
const { createBackoff } = require('./backoff');
const { CancelSource, CancelledError } = require('./cancel');
const { systemScheduler } = require('./scheduler');

const SETTLED = new Set(['completed', 'failed', 'cancelled']);

function checkRetries(retries) {
  if (!Number.isInteger(retries) || retries < 0) {
    throw new RangeError(`retries must be an integer of at least 0, got ${retries}`);
  }
}

/**
 * One unit of work in a queue, made by {@link JobQueue#add}. Read its fields; do not set them.
 */
class Job {
  constructor(id, fn, retries) {
    /** @type {string} */
    this.id = id;
    /** @type {'waiting' | 'running' | 'retrying' | 'completed' | 'failed' | 'cancelled'} */
    this.state = 'waiting';
    /** How many times the job's function has been called. */
    this.attempts = 0;
    /** How many times the job may run again after its function failed. */
    this.retries = retries;
    /** The value of a completed job. */
    this.value = undefined;
    /** The last error of a job that failed, is retrying or was cancelled. */
    this.error = undefined;
    /** Resolves with the job's value; rejects with its last error, or a CancelledError. */
    this.result = new Promise((resolve, reject) => {
      this._resolve = resolve;
      this._reject = reject;
    });
    // A job whose result nobody awaits must not be reported as an unhandled rejection.
    this.result.catch(() => {});
    this._fn = fn;
    this._source = new CancelSource();
    this._timer = null;
  }

  /** The signal the job's function gets: it is cancelled when the job is. */
  get signal() {
    return this._source.signal;
  }

  /** Whether the job is completed, failed or cancelled. */
  get settled() {
    return SETTLED.has(this.state);
  }
}

/**
 * A queue of asynchronous jobs with a concurrency limit, retries with exponential backoff,
 * cancellation and events. See README.md for the behaviour in full.
 */
class JobQueue extends Emitter {
  /**
   * @param {object} [options]
   * @param {number} [options.concurrency] How many jobs run at the same time (default 1).
   * @param {number} [options.retries] How many times a failed job runs again (default 0).
   * @param {{ base?: number, factor?: number, max?: number }} [options.backoff] The delays between attempts.
   * @param {{ now(): number, setTimer(callback: () => void, delayMs: number): { cancel(): void } }} [options.scheduler]
   *   Where the queue sets its timers (default: real time).
   */
  constructor(options = {}) {
    super();
    const { concurrency = 1, retries = 0, backoff, scheduler = systemScheduler } = options;
    checkRetries(retries);
    this._retries = retries;
    this._backoff = createBackoff(backoff);
    this._scheduler = scheduler;
    this._pool = new WorkerPool((job) => this._run(job), concurrency);
    this._pool.onIdle = () => this._checkDrained();
    this._jobs = new Map();
    this._nextId = 1;
    this._drainWaiters = [];
  }

  /**
   * Add a job. `fn(signal, attempt)` is called when the job's turn comes.
   *
   * @param {(signal: import('./cancel').CancelSignal, attempt: number) => unknown} fn
   * @param {object} [options]
   * @param {number} [options.retries] Overrides the queue's `retries` for this job.
   * @param {import('./cancel').CancelSignal} [options.signal] Cancelling it cancels the job.
   * @param {string} [options.id] The job's id (default `job-1`, `job-2`, ...).
   * @returns {Job}
   */
  add(fn, options = {}) {
    if (typeof fn !== 'function') throw new TypeError('a job must be a function');
    const { retries = this._retries, signal, id = `job-${this._nextId++}` } = options;
    checkRetries(retries);
    if (this._jobs.has(id)) throw new Error(`a job with id ${id} already exists`);
    const job = new Job(id, fn, retries);
    this._jobs.set(id, job);
    this.emit('added', job);
    this._pool.push(job);
    if (signal) signal.onCancel((reason) => this.cancel(id, reason));
    return job;
  }

  /** The job with this id, or undefined. */
  get(id) {
    return this._jobs.get(id);
  }

  /**
   * Cancel a job that has not settled yet.
   * @param {string} id
   * @param {unknown} [reason]
   * @returns {boolean} Whether the job was cancelled by this call.
   */
  cancel(id, reason) {
    const job = this._jobs.get(id);
    if (!job || job.settled) return false;
    if (job.state === 'waiting') this._pool.remove(job);
    job.state = 'cancelled';
    job.error = new CancelledError(reason);
    job._source.cancel(reason);
    this.emit('cancelled', job);
    job._reject(job.error);
    this._checkDrained();
    return true;
  }

  /** Resolves once the queue is idle (see README.md). */
  drain() {
    return new Promise((resolve) => {
      this._drainWaiters.push(resolve);
      this._checkDrained();
    });
  }

  /** The worker of the pool: one attempt of one job. */
  async _run(job) {
    if (job.state === 'cancelled') return;
    job.state = 'running';
    job.attempts += 1;
    this.emit('active', job);
    let value;
    try {
      value = await job._fn(job.signal, job.attempts);
    } catch (error) {
      this._failed(job, error);
      return;
    }
    if (job.state === 'cancelled') return; // it finished after it was cancelled: stays cancelled
    job.state = 'completed';
    job.value = value;
    this.emit('completed', job, value);
    job._resolve(value);
  }

  _failed(job, error) {
    job.error = error;
    if (job.attempts <= job.retries) {
      const delay = this._backoff.delay(job.attempts);
      job.state = 'retrying';
      this.emit('retrying', job, error, delay);
      job._timer = this._scheduler.setTimer(() => {
        job._timer = null;
        job.state = 'waiting';
        this._pool.push(job);
      }, delay);
      return;
    }
    job.state = 'failed';
    this.emit('failed', job, error);
    job._reject(error);
  }

  _checkDrained() {
    if (this._pool.active > 0 || this._pool.waiting > 0) return;
    for (const resolve of this._drainWaiters.splice(0)) resolve();
  }
}

module.exports = { JobQueue, Job };
