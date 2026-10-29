/**
 * Runtime narrowing for the untyped IPC payloads the chat-stream handlers read.
 *
 * `IPCMessage.payload` is `Record<string, unknown>` because one envelope carries
 * every message type, so a handler cannot take its payload type from the
 * envelope alone. A cast would silence the compiler without answering the
 * reader; these functions read the fields a handler uses and return the shape
 * the backend sent, or `null` when the payload is not that message.
 *
 * Each shape names only what this side reads of the original message, not the
 * whole of it: the webview is the final consumer of the backend's data, so it
 * is free to look at a subset (see the original-data principle).
 */
import type { ApiFailureKind, RuntimeTaskState } from '@/shared';
import type { ApiRecoveryStatus } from './types';

/** The recovery phases a status can show. `idle` means "no status" and is not one. */
type RecoveryPhase = 'waiting' | 'compacting' | 'continuing' | 'failed';

/*
 * Written as lookups over the declared unions, so adding a phase, a failure kind
 * or a task state is a compile error here until it is listed — a plain array
 * would silently fall out of date.
 */
const RECOVERY_PHASES: Record<RecoveryPhase, true> = {
  waiting: true, compacting: true, continuing: true, failed: true,
};
const API_FAILURE_KINDS: Record<ApiFailureKind, true> = {
  network: true, server: true, rate: true, context: true, output: true,
};
const RUNTIME_TASK_STATES: Record<RuntimeTaskState, true> = {
  queued: true, starting: true, running: true, waiting: true, resuming: true, stopping: true, completed: true, cancelled: true, failed: true,
};

function isOneOf<T extends string>(table: Record<T, true>, value: unknown): value is T {
  return typeof value === 'string' && Object.prototype.hasOwnProperty.call(table, value);
}

/** The fields of a runtime task the queue handler reacts to (a subset of `RuntimeTask`). */
export interface QueueTaskEntry {
  state: RuntimeTaskState;
  /** The optimistic message row the task belongs to, when the backend knows it. */
  userMessageId?: string;
  /** Present once the task started; absent while it is still queued. */
  startedAt?: number;
}

/** The part of a TASK_QUEUE_CHANGED payload the queue handler reads. */
export interface TaskQueueSnapshot {
  tasks: QueueTaskEntry[];
  changedTask?: QueueTaskEntry;
}

function isQueueTaskEntry(value: unknown): value is QueueTaskEntry {
  if (typeof value !== 'object' || value === null) return false;
  // Narrowed to an object above, so reading candidate fields as `unknown` is honest.
  const task = value as Partial<Record<keyof QueueTaskEntry, unknown>>;
  return isOneOf(RUNTIME_TASK_STATES, task.state)
    && (task.userMessageId === undefined || typeof task.userMessageId === 'string')
    && (task.startedAt === undefined || typeof task.startedAt === 'number');
}

/** API_RECOVERY_STATUS → the status the indicator renders, or `null` if unreadable. */
export function readApiRecoveryStatus(payload: Record<string, unknown> | undefined): ApiRecoveryStatus | null {
  const phase = payload?.phase;
  const attempt = payload?.attempt;
  if (!isOneOf(RECOVERY_PHASES, phase) || typeof attempt !== 'number') return null;
  const retryAt = payload?.retryAt;
  const kind = payload?.kind;
  const maxAttempts = payload?.maxAttempts;
  return {
    phase,
    attempt,
    retryAt: typeof retryAt === 'number' ? retryAt : undefined,
    kind: isOneOf(API_FAILURE_KINDS, kind) ? kind : undefined,
    maxAttempts: typeof maxAttempts === 'number' ? maxAttempts : undefined,
  };
}

/** TASK_QUEUE_CHANGED → the snapshot, or `null` if any part of it is unreadable. */
export function readTaskQueueSnapshot(payload: Record<string, unknown> | undefined): TaskQueueSnapshot | null {
  const tasks = payload?.tasks;
  if (!Array.isArray(tasks)) return null;
  const changedTask = payload?.changedTask;
  if (changedTask !== undefined && !isQueueTaskEntry(changedTask)) return null;
  const readable = tasks.filter(isQueueTaskEntry);
  // All or nothing: the handler moves message delivery states according to this
  // snapshot, and a dropped task would read as one that left the queue.
  if (readable.length !== tasks.length) return null;
  return { tasks: readable, changedTask };
}
