import type { EngineEventEnvelope, NativeProviderProfile } from './engine-event';

/** App-owned native tasks; never Claude workflow records. */
export type NativeTaskStatus = 'queued' | 'starting' | 'running' | 'waiting_permission'
  | 'waiting_workspace' | 'stopping' | 'completed' | 'failed' | 'cancelled'
  | 'interrupted' | 'budget_exhausted' | 'uncertain';

export interface NativeTaskUsage {
  requests: number;
  knownPromptTokens: number;
  knownCompletionTokens: number;
  unknownPromptRequests: number;
  unknownCompletionRequests: number;
}

/** Absent for a read-only child, which reads the chat's own folders, and for a legacy shared-workspace child. */
export interface NativeTaskWorkspace {
  kind: 'worktree';
  schemaVersion: 1;
  worktreeId: string;
  state: 'preparing' | 'ready' | 'failed' | 'interrupted';
  sourceCwd: string;
  path: string;
  sourceHead?: string;
  baselineSha256?: string;
  preparedAt?: string;
  fileCount?: number;
  totalBytes?: number;
  inheritedDirtyPathCount?: number;
  error?: string;
}

export interface NativeTaskChanges {
  schemaVersion: 1;
  state: 'ready' | 'incomplete' | 'unavailable';
  manifestSha256?: string;
  baselineSha256?: string;
  capturedAt?: string;
  changedFiles?: number;
  appliedToSource: false;
  error?: string;
}

export type NativeTaskFileEncoding = 'utf8' | 'utf8_bom' | 'utf16_le' | 'utf16_be' | 'binary';
export interface NativeTaskFileVersion {
  sha256: string;
  bytes: number;
  mode: string;
  encoding: NativeTaskFileEncoding;
}
export interface NativeTaskChangedFile {
  fileId: string;
  path: string;
  change: 'added' | 'modified' | 'deleted' | 'mode_changed';
  before: NativeTaskFileVersion | null;
  after: NativeTaskFileVersion | null;
  /** Lines added and removed; absent for a binary or very large file. */
  lines?: { added: number; removed: number };
}
export interface NativeTaskChangesPage {
  workspace: NativeTaskWorkspace | null;
  changes: NativeTaskChanges | null;
  files: NativeTaskChangedFile[];
  nextOffset: number | null;
}
export interface NativeTaskChangeFilePage {
  fileId: string;
  side: 'before' | 'after';
  path: string;
  dataBase64: string;
  offset: number;
  totalBytes: number;
  sha256: string;
  encoding: NativeTaskFileEncoding;
  nextOffset: number | null;
}
export interface NativeTaskWorkspaceAvailability {
  worktreeAvailable: boolean;
  savedChangesAvailable: boolean;
  worktreeError?: string;
  savedChangesError?: string;
}
/** The exact parent-file diff one confirmation would write. */
export interface NativeTaskApplyFile {
  path: string;
  change: 'added' | 'modified' | 'deleted' | 'mode_changed';
  beforeText: string;
  afterText: string;
  conflict: string | null;
}
export interface NativeTaskApplyPreview {
  applyId: string | null;
  files: NativeTaskApplyFile[];
  conflicts: Array<{ path: string; reason: string }>;
  canApply: boolean;
  expiresAt?: string;
  message?: string;
}
export interface NativeTaskApplyResult {
  status: string;
  applyId: string;
  files: string[];
}
/** One change run in a recorded native edit, for the review sheet's per-hunk revert. */
export interface NativeEditRevertHunk {
  beforeStart: number;
  afterStart: number;
  beforeLines: string[];
  afterLines: string[];
}
export interface NativeEditRevertPreview {
  previewId?: string;
  path: string;
  canRevert: boolean;
  reason?: string;
  fileLevel?: boolean;
  hunks: NativeEditRevertHunk[];
  expiresAt?: string;
}

/** Immutable owned evidence mirrored into root and child journals. */
export interface NativeWorktreePreparedReceipt {
  schemaVersion: 1;
  worktreeId: string;
  baselineSha256: string;
  sourceHead: string;
  sourceCwd: string;
  executionCwd: string;
  preparedAt: string;
}
export interface NativeWorktreeResultReceipt {
  schemaVersion: 1;
  worktreeId: string;
  manifestSha256: string;
  baselineSha256: string;
  changedFiles: number;
  capturedAt: string;
  appliedToSource: false;
}

export interface NativeTask {
  taskId: string;
  rootSessionId: string;
  rootRunId: string;
  childSessionId: string;
  childRunId: string;
  parentSessionId: string;
  launchToolCallId: string;
  depth: 1;
  title: string;
  /** The agent file the task runs as; absent on a plain task and in older records. */
  agent?: string;
  /** The model the agent file names, when the task runs on it instead of the chat's model. */
  model?: string;
  /** Why the task runs on the chat's model although its agent file names another. */
  modelNotice?: string;
  status: NativeTaskStatus;
  createdAt: string;
  startedAt?: string;
  endedAt?: string;
  /** Absent unless the parent asked for a time limit. */
  deadlineAt?: string | null;
  /** The earlier task whose saved changes this one started from. */
  continuedFrom?: string | null;
  limits: { maxRequests: number; maxToolCalls: number; maxContextJsonBytes: number };
  consumed: { requests: number; toolCalls: number; contextJsonBytes: number };
  usage: NativeTaskUsage;
  readOnly: boolean;
  workspace?: NativeTaskWorkspace;
  /** The child's latest note of what it is doing and why (`report_progress`), shown as written. */
  progress?: { doing: string; why?: string; at: string };
  /** How many messages the user wrote to this task while it ran (`steer_message`); absent when none. */
  userMessages?: number;
  error?: string;
  pendingPermission?: {
    requestId: string;
    toolCallId: string;
    name: string;
    arguments: Record<string, unknown>;
    preview: unknown;
  };
  result?: {
    receiptId: string;
    text: string;
    truncated: boolean;
    totalBytes: number;
    nextOffset: number | null;
    outputPath?: string;
    sha256: string;
    sourceHeadSeq: number;
    sourceJournalSha256: string;
    inspectionRequired: boolean;
    changes?: NativeTaskChanges;
  };
}

export interface NativeTaskGroup {
  schemaVersion: 1;
  rootSessionId: string;
  rootRunId: string;
  /** Root journal sequence of the latest delegation-owned change. */
  revision: number;
  status: 'running' | 'waiting' | 'stopping' | 'completed' | 'failed' | 'cancelled' | 'interrupted';
  tasks: NativeTask[];
  /** Set only by histories from when a group had a time limit. */
  deadlineAt?: string | null;
  limits: { maxChildren: number; maxConcurrentChildren: number; maxChildRequests: number; maxChildToolCalls: number; maxChildContextJsonBytes: number };
  consumed: { children: number; childRequests: number; childToolCalls: number; childContextJsonBytes: number };
  parentUsage: NativeTaskUsage;
  childUsage: NativeTaskUsage;
  /** Checked backend aggregate; older saved snapshots may not contain it. */
  totalUsage?: NativeTaskUsage;
}

/** A chat's last merge of task results (`merge_task_results`), as `GET_NATIVE_TASKS` sends it. */
export interface NativeTaskMerge {
  schemaVersion: 1;
  mergeId: string;
  /** Open: the merge worktree is one of the lead's folders. Applied: it is in the project. */
  state: 'open' | 'applied';
  runId: string;
  sourceCwd: string;
  tree: string;
  tasks: Array<{ taskId: string; title?: string; changedFiles: number; merged: string[]; already: string[]; conflicts: NativeTaskMergeConflict[] }>;
  /** What the lead has to resolve in the merge worktree; the reason is the core's own text. */
  conflicts: NativeTaskMergeConflict[];
  /** Tasks that could not be merged, with why. The others went in. */
  skipped: Array<{ taskId: string; reason: string }>;
  createdAt: string;
  appliedAt?: string;
}

export interface NativeTaskMergeConflict {
  path: string;
  taskId: string;
  title?: string;
  reason: string;
  /** The file carries conflict markers; otherwise it still has the earlier version. */
  markers: boolean;
}

/** One step of a `propose_task_plan` plan, with the core's own field names. */
export interface NativeTaskPlanStep {
  id: string;
  title: string;
  /** An agent file's name; none is the general agent. */
  agent?: string;
  prompt: string;
  context: string;
  /** Globs relative to the project the step should keep to; none is the whole project. */
  scope: string[];
  read_only: boolean;
  depends_on: string[];
  /** `source`, or the id of a step it depends on whose saved changes it starts from. */
  base: string;
  /** Set by the user: a later plan of this chat keeps the step as it is. */
  locked: boolean;
}

export interface NativeTaskPlan {
  goal: string;
  steps: NativeTaskPlanStep[];
  max_parallel?: number;
}

/** Two writing steps that may change the same files at the same time. */
export interface NativeTaskPlanWarning {
  kind: 'scope';
  steps: [string, string];
}

export interface NativeTaskScope {
  workingDir: string;
  rootSessionId: string;
  rootRunId: string;
  taskId: string;
}

/** Immutable reciprocal child ownership, generated by the core before enqueue. */
export interface NativeDelegationMetadata {
  schemaVersion: 1;
  taskId: string;
  rootSessionId: string;
  rootRunId: string;
  parentSessionId: string;
  parentRunId: string;
  launchToolCallId: string;
  depth: 1;
  canonicalRoots: string[];
  worktree?: { schemaVersion: 1; worktreeId: string; sourceCwd: string; intendedPath: string };
}

export interface NativeTaskDetailRequest extends NativeTaskScope {
  /** UTF-8 byte offset on a character boundary; each page is at most 16 KiB. */
  resultOffset?: number;
}

export interface NativeTaskDetail {
  task: NativeTask;
  prompt: string;
  context: string;
  provider: NativeProviderProfile;
  roots: string[];
  engineEvents: EngineEventEnvelope[];
  nativeRunActive: boolean;
  /** Explicit paged access to the verified saved result; callers provide no file path. */
  resultPage?: { text: string; totalBytes: number; nextOffset: number | null };
  workspaceAvailability?: NativeTaskWorkspaceAvailability;
}

export interface NativeTaskChangesRequest extends NativeTaskScope { offset?: number }
export interface NativeTaskChangeFileRequest extends NativeTaskScope { fileId: string; side: 'before' | 'after'; offset?: number }
export interface OpenNativeTaskFolderRequest extends NativeTaskScope { target: 'worktree' | 'saved_changes' }

export interface NativeTaskPermissionAnswer extends NativeTaskScope {
  childSessionId: string;
  childRunId: string;
  requestId: string;
  toolCallId: string;
  approved: boolean;
}

export function isNativeTaskTerminal(status: NativeTaskStatus): boolean {
  return ['completed', 'failed', 'cancelled', 'interrupted', 'budget_exhausted', 'uncertain'].includes(status);
}
