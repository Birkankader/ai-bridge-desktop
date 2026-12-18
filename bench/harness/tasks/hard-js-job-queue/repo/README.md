# taskline

An in-process queue for asynchronous jobs: a concurrency limit, retries with exponential backoff,
cancellation, events, and a way to wait until everything is done. No dependencies; Node.js 18 or
later.

```js
const { JobQueue, CancelSource } = require('taskline');

const queue = new JobQueue({ concurrency: 4, retries: 2 });
queue.on('failed', (job, error) => console.error(`${job.id} failed:`, error));

const source = new CancelSource();
const job = queue.add((signal, attempt) => downloadReport(signal), { signal: source.signal });
job.result.then((report) => save(report));

await queue.drain(); // every job has completed, failed for good or been cancelled
```

## API

### `new JobQueue(options)`

| Option | Default | Meaning |
|---|---|---|
| `concurrency` | `1` | How many jobs run at the same time; an integer of at least 1 |
| `retries` | `0` | How many times a job whose function fails is run again |
| `backoff` | `{ base: 100, factor: 2, max: 30000 }` | The delays before retries (see [Retries](#retries)) |
| `scheduler` | real time | Where the queue sets its timers; pass a `ManualScheduler` in tests |

### `queue.add(fn, options)` → `Job`

Adds a job at the end of the queue. When its turn comes, `fn(signal, attempt)` is called: `signal`
is the job's `CancelSignal`, cancelled when the job is cancelled, and `attempt` is 1 the first time,
2 for the first retry, and so on. `fn` may return a value or a promise.

| Option | Meaning |
|---|---|
| `retries` | Overrides the queue's `retries` for this job |
| `signal` | A `CancelSignal` of your own (`new CancelSource().signal`); cancelling it cancels the job, like `queue.cancel` |
| `id` | The job's id; by default `job-1`, `job-2`, ... |

### `Job`

| Field | Meaning |
|---|---|
| `id` | The job's id |
| `state` | `'waiting'`, `'running'`, `'retrying'` (waiting for its next attempt), `'completed'`, `'failed'` or `'cancelled'` |
| `attempts` | How many times `fn` has been called |
| `result` | A promise: resolves with the value of `fn`; rejects with the last error when the job fails for good, or with a `CancelledError` when it is cancelled |

A job is *settled* when it is completed, failed or cancelled; a settled job never changes again.

### `queue.cancel(id, reason)` → `boolean`

Cancels the job (see [Cancellation](#cancellation)). Returns `true` when this call cancelled it,
`false` when there is no such job or it has already settled.

### `queue.drain()` → `Promise<void>`

Resolves once the queue is idle (see [Waiting for the queue](#waiting-for-the-queue)).

### `queue.on(event, listener)` → `() => void`, `queue.off(event, listener)`

Adds or removes a listener (see [Events](#events)). `on` returns a function that removes the
listener.

### `CancelSource`, `CancelSignal`, `CancelledError`

`new CancelSource()` has a `signal` and `cancel(reason)`. A signal has `cancelled`, `reason`,
`onCancel(listener)` and `throwIfCancelled()`. A cancelled job's `result` rejects with a
`CancelledError`, whose `code` is `'ECANCELLED'` and whose `reason` is the reason given to
`cancel`.

### `ManualScheduler`

A scheduler for tests, whose time moves only when told to: `new ManualScheduler(start = 0)`.

- `scheduler.now()`: the current time.
- `await scheduler.advance(ms)`: moves time forward by `ms`, runs each timer that falls due on the
  way, in order, and lets ready promise callbacks run after each one.
- `await scheduler.flush()`: lets ready promise callbacks run, without moving time.
- `scheduler.pending`: how many timers are set and have neither run nor been cancelled.

## Behaviour

### Running

Jobs start in the order they were added, at most `concurrency` at a time. A running job holds its
place until its function returns or throws, also after it was cancelled. A job waiting for a retry
does not hold a place.

### Retries

When `fn` throws or rejects and the job has retries left (it has run at most `retries` times), the
job becomes `retrying`: a `retrying` event is emitted and the job waits, then goes to the end of
the queue and runs again. The wait before retry number *n* (1 for the first retry) is
`min(max, base * factor^(n - 1))` milliseconds of the scheduler's time: with the defaults 100, 200,
400, ... and never more than 30 seconds.

When the job has no retries left, it *fails*: its state becomes `failed`, a `failed` event is
emitted, and `result` rejects with the error.

### Cancellation

A job is cancelled by `queue.cancel(id)` or by cancelling the `signal` given to `add`. Cancelling
settles the job at once, whatever it is doing: its state becomes `cancelled`, a `cancelled` event is
emitted, and `result` rejects with a `CancelledError`.

- A waiting job is taken off the queue and never runs.
- A running job's `signal` is cancelled, so `fn` can stop early.
- A job waiting for a retry is not run again.

Once cancelled, a job stays cancelled. Its function is never called again, and whatever a function
that was running returns or throws afterwards is ignored: there is no `completed`, `failed` or
`retrying` event for it.

### Waiting for the queue

`queue.drain()` resolves once the queue is idle: no job is waiting to start, no job's function is
running, and no job is waiting for a retry. It waits for jobs added after it was called, too. On a
queue that is already idle it resolves at once.

### Events

The queue emits, with these arguments:

| Event | Arguments | When |
|---|---|---|
| `added` | `job` | `add` was called |
| `active` | `job` | `fn` is about to be called (once per attempt) |
| `retrying` | `job, error, delay` | an attempt failed and the job will run again after `delay` ms |
| `completed` | `job, value` | the job completed |
| `failed` | `job, error` | the job failed for good |
| `cancelled` | `job` | the job was cancelled |
| `error` | `{ event, error }` | a listener threw (below) |

Listeners are called synchronously, in the order they were added.

A listener that throws never affects the queue or its jobs: the exception is caught, the `error`
listeners are called with `{ event, error }` (the name of the event whose listener threw, and what
it threw), and the queue goes on as if the listener had returned normally; the other listeners of
that event are still called. An exception thrown by an `error` listener is ignored, and so is a
listener's exception when there is no `error` listener.

## Development

    npm test

The tests use Node's own test runner and a `ManualScheduler`, so they never wait for real time.
