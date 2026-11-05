export type RuntimeTaskState = 'queued' | 'starting' | 'running' | 'waiting' | 'resuming' | 'stopping' | 'completed' | 'cancelled' | 'failed';

/** Identity/counts only: global snapshots never expose child prompts or permissions. */
export interface NativeTaskRelationship {
  runtimeId: 'native';
  rootSessionId: string;
  rootRunId: string;
  nativeTaskId?: string;
  pendingPermissionCount?: number;
}

export type QueuedAttachment =
  | { type: 'image'; fileName: string; mimeType: string; base64: string }
  | { type: 'file'; fileName: string; absolutePath: string }
  | { type: 'folder'; folderName: string; absolutePath: string };

/** Kept by the backend until admission; shared only with this session's views. */
export interface QueuedPrompt {
  content: string;
  attachments?: QueuedAttachment[];
  inputMode?: string;
  model?: string;
}

export interface QueuedMessage extends QueuedPrompt {
  sessionId: string;
  userMessageId: string;
}

/**
 * A message that waited in a built-in chat's queue when AI Bridge last closed, listed by
 * `GET_RUNTIME_TASKS` (`heldMessages`) and pushed as `NATIVE_HELD_MESSAGES`. Nothing sends it by
 * itself: the user sends, edits or removes it.
 */
export interface HeldMessage extends QueuedMessage {
  /** The condition of a `/goal` send. */
  goal?: string;
  queuedAt: string;
  heldAt: string;
}

export interface RuntimeTask {
  id: string;
  sessionId: string;
  workingDir: string;
  state: RuntimeTaskState;
  createdAt: number;
  startedAt?: number;
  error?: string;
  userMessageId?: string;
  replacedBy?: string;
  /** Written to the CLI, awaiting its consumption acknowledgement. */
  steering?: boolean;
  native?: NativeTaskRelationship;
  /** Cooperative native ownership may remain alive without occupying capacity. */
  slotHeld?: boolean;
}

export interface RuntimeTaskSnapshot {
  limit: number;
  tasks: RuntimeTask[];
  changedTask?: RuntimeTask;
}

export interface RuntimeProcessUsage {
  pid: number;
  sessionId?: string;
  workingDir?: string;
  cpuPercent: number | null;
  rssBytes: number | null;
  processCount: number;
}

export interface RuntimeResources extends RuntimeTaskSnapshot {
  sampledAt: number;
  connectedViews: number;
  backend: RuntimeProcessUsage;
  cli: RuntimeProcessUsage[];
  measurementError?: string;
}
