/** File-only checkpoints. Requests always include { sessionId, workingDir }. */
export interface NativeCheckpoint {
  checkpointId: string;
  runId: string;
  messageId: string;
  turnSeq: number;
  createdAt: string;
  label: string;
  fileCount: number;
  /** Approved commands dispatched in the turn; their file effects are outside this ledger. */
  commandCount: number;
  status: string;
}

export type NativeRestoreStatus = 'completed' | 'cancelled' | 'failed' | 'recovery_required';
export interface NativeRestoreFile {
  path: string;
  status: string;
  error?: string;
}
export interface NativeRestoreResult {
  restoreId: string;
  status: NativeRestoreStatus;
  files: NativeRestoreFile[];
  error?: string;
}
export interface NativeRestoreState {
  restoreId: string;
  checkpointId: string;
  status: string;
  files: NativeRestoreFile[];
  error?: string;
}
export interface NativeCheckpointsResponse {
  checkpoints: NativeCheckpoint[];
  restore: NativeRestoreState | null;
  recovery: NativeRestoreState | null;
}
export interface NativeCheckpointConflict { path: string; reason: string }
export interface NativeCheckpointFile {
  path: string;
  action: 'modify' | 'delete';
  /** Current workspace text; these display fields never authorize writes. */
  beforeText: string;
  /** Exact checkpoint content decoded for display (empty for deletion). */
  afterText: string;
  encoding: string;
  beforeHash: string | null;
  afterHash: string | null;
  conflict?: string | null;
}
export interface NativeCheckpointCommand {
  toolCallId: string;
  outcome: 'success' | 'error' | 'unknown' | 'terminated';
}
export interface NativeCheckpointPreview {
  previewId: string;
  checkpointId: string;
  expiresAt: string;
  journalSeq: number;
  files: NativeCheckpointFile[];
  conflicts: NativeCheckpointConflict[];
  canRestore: boolean;
  /** Approved commands that ran in the turn; their file effects are not restorable here. */
  commands: NativeCheckpointCommand[];
  commandInspectionRequired: boolean;
  commandChangesExcluded: true;
}
