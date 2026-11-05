/**
 * The turn inspector's three answers (`GET_NATIVE_TURNS`, `GET_NATIVE_TURN_TRACE`, `GET_NATIVE_TURN_RECORDS`).
 * The trace is a summary the core derives from a turn's journal records; every step names the `seq` of the
 * records it came from, and `GET_NATIVE_TURN_RECORDS` serves those records whole and unedited.
 */

export interface NativeTurnListItem {
  /** The `seq` of the turn's `turn_started` record: what the other two requests name the turn by. */
  seq: number;
  runId: string;
  timestamp: string;
  /** The first 80 characters of the message; the record itself is reachable through the records request. */
  preview: string;
}

export interface NativeTurnList {
  /** Newest first. */
  turns: NativeTurnListItem[];
  /** How many older turns are not listed. */
  turnsOmitted: number;
}

export type NativeTurnStatus = 'completed' | 'failed' | 'cancelled' | 'budget_exhausted' | 'running' | 'interrupted' | 'unknown' | (string & {});

export interface NativeTurnTotals {
  requests: number;
  retries: number;
  promptTokens: number;
  cachedTokens: number;
  /** Whether any request said anything about its cache: zero cached tokens without it is "not reported". */
  cacheReported: boolean;
  completionTokens: number;
  toolCalls: number;
  toolErrors: number;
  /** Calls the app refused before running them. */
  notStarted: number;
  approvalWaitMs: number;
}

export interface NativeTurnSummary {
  seq: number;
  runId: string | null;
  startedAt: string;
  endedAt: string | null;
  /** The `seq` of the turn's `turn_ended` record; null while it has none. The turn's own `seq` is its start. */
  endSeq: number | null;
  status: NativeTurnStatus;
  durationMs: number | null;
  totals: NativeTurnTotals;
}

interface StepBase {
  /** The journal records this step was computed from (never the streamed frames). */
  seqs: number[];
  at: string;
  /** Milliseconds from the start of the turn. */
  offsetMs: number | null;
  durationMs: number | null;
}

export interface NativeTurnRetry {
  seq: number;
  attempt: number | null;
  /** The HTTP status, or null for a connection that failed. */
  status: number | null;
  reason: 'http' | 'connection' | string | null;
  delaySeconds: number | null;
}

export interface NativeTurnRequestStep extends StepBase {
  kind: 'request';
  requestId: string;
  purpose: string;
  model: string | null;
  protocol: string | null;
  messageCount: number | null;
  contextJsonBytes: number | null;
  retries: NativeTurnRetry[];
  /** From the request to its first streamed frame. */
  firstTokenMs: number | null;
  frames: number;
  usage: { promptTokens: number | null; cachedTokens: number | null; completionTokens: number | null } | null;
  outcome: 'ok' | 'error' | 'cancelled' | 'running' | 'incomplete';
  answer: { seq: number; textChars: number; reasoningChars: number; toolCalls: number } | null;
  error: string | null;
}

export interface NativeTurnToolStep extends StepBase {
  kind: 'tool';
  toolCallId: string;
  name: string;
  preview: string;
  permission: { requestedSeq: number | null; resolvedSeq: number | null; waitMs: number | null; approved: boolean | null; cancelled: boolean | null } | null;
  outcome: 'ok' | 'error' | 'not_started' | 'unknown' | 'running' | 'no_result' | (string & {});
  isError: boolean;
  resultBytes: number | null;
  error: string | null;
}

export interface NativeTurnEventStep extends StepBase {
  kind: 'event';
  type: string;
  label: string;
}

export type NativeTurnStep = NativeTurnRequestStep | NativeTurnToolStep | NativeTurnEventStep;

export interface NativeTurnTrace {
  turn: NativeTurnSummary;
  steps: NativeTurnStep[];
  /** Steps past the list's cap, counted but not listed. */
  stepsOmitted: number;
  /** The turn was too large to read whole and the list stops early. */
  truncated: boolean;
  bytesRead: number;
}

export interface NativeTurnRecords {
  /** Whole and unedited, in journal order. */
  records: unknown[];
}
