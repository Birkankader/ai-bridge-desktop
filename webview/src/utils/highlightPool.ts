import type { HighlightAnswer, HighlightResult, HighlightJob, HtmlJob, TokensJob } from './highlightCore';

/** Two workers at most: a block that takes long leaves the other one for the rest of the chat. */
const POOL_SIZE = 2;
/** A grammar that runs away cannot be interrupted, only ended with its worker. Long enough for a first load. */
export const JOB_TIMEOUT_MS = 20_000;
/** Every worker holds its own grammars, so an idle pool gives the memory back. */
export const IDLE_MS = 120_000;
/** Failures in a row before this window stops asking and stays on the main thread. */
const MAX_FAILURES = 2;

interface Queued {
  id: number;
  job: HighlightJob;
  resolve: (result: HighlightResult | string | null) => void;
  reject: (error: Error) => void;
}

interface Slot {
  worker: Worker;
  queued: Queued | null;
  timer?: ReturnType<typeof setTimeout>;
}

let slots: Slot[] = [];
const queue: Queued[] = [];
let failures = 0;
let nextId = 0;
let idleTimer: ReturnType<typeof setTimeout> | undefined;

/** False when workers cannot run here or keep failing: the caller then uses the main thread. */
export function highlightWorkerAvailable(): boolean {
  return typeof Worker !== 'undefined' && failures < MAX_FAILURES;
}

function remove(slot: Slot) {
  clearTimeout(slot.timer);
  slot.worker.terminate();
  slots = slots.filter((other) => other !== slot);
}

function answered(slot: Slot, answer: HighlightAnswer) {
  const queued = slot.queued;
  if (!queued || queued.id !== answer.id) return;
  clearTimeout(slot.timer);
  slot.queued = null;
  failures = 0;
  if ('error' in answer) queued.reject(new Error(answer.error));
  else queued.resolve(answer.result);
  drain();
}

function died(slot: Slot) {
  const queued = slot.queued;
  remove(slot);
  failures += 1;
  queued?.reject(new Error('The highlighting worker stopped.'));
  drain();
}

/** Plain text for this block, not the main thread: the same source could freeze the window there. */
function timedOut(slot: Slot) {
  const queued = slot.queued;
  remove(slot);
  failures += 1;
  queued?.resolve(null);
  drain();
}

function spawn(): Slot | null {
  try {
    const worker = new Worker(new URL('./highlight.worker.ts', import.meta.url), { type: 'module' });
    const slot: Slot = { worker, queued: null };
    worker.onmessage = (event: MessageEvent<HighlightAnswer>) => answered(slot, event.data);
    worker.onerror = () => died(slot);
    worker.onmessageerror = () => died(slot);
    slots.push(slot);
    return slot;
  } catch {
    // Refused outright, by a content policy for instance: asking again cannot help.
    failures = MAX_FAILURES;
    return null;
  }
}

function drain() {
  clearTimeout(idleTimer);
  while (queue.length > 0) {
    if (!highlightWorkerAvailable()) {
      for (const queued of queue.splice(0)) queued.reject(new Error('No highlighting worker.'));
      break;
    }
    const slot = slots.find((candidate) => !candidate.queued) ?? (slots.length < POOL_SIZE ? spawn() : null);
    if (!slot) {
      if (highlightWorkerAvailable()) return;
      continue;
    }
    const queued = queue.shift() as Queued;
    slot.queued = queued;
    slot.timer = setTimeout(() => timedOut(slot), JOB_TIMEOUT_MS);
    slot.worker.postMessage({ ...queued.job, id: queued.id });
  }
  if (slots.length > 0 && slots.every((slot) => !slot.queued)) {
    idleTimer = setTimeout(() => {
      for (const slot of slots) remove(slot);
    }, IDLE_MS);
  }
}

/**
 * Runs one job on a worker. Resolves with its result, or with null when it took too long and the
 * block stays plain. Rejects when no worker could do it, which is the caller's cue to use the
 * main thread.
 */
export function runOnWorker(job: TokensJob): Promise<HighlightResult | null>;
export function runOnWorker(job: HtmlJob): Promise<string | null>;
export function runOnWorker(job: HighlightJob): Promise<HighlightResult | string | null> {
  return new Promise((resolve, reject) => {
    nextId += 1;
    queue.push({ id: nextId, job, resolve, reject });
    drain();
  });
}
