/** File checkpoints: the ledger of the file tools plus per-turn workspace snapshots. Requests always include { sessionId, workingDir }. */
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
  /** Files that differ across the turn's workspace snapshots beside the ones `fileCount` counts. */
  commandFileCount?: number;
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
  /** Set when the file comes from a workspace snapshot rather than from the file tools' ledger. */
  source?: 'command';
  /** No text to compare: the bytes do not decode, or they are too many to show. Restored all the same. */
  binary?: boolean;
  textOmitted?: boolean;
}
export type NativeWorkspaceSnapshotStatus = 'captured' | 'not_git' | 'timed_out' | 'too_slow' | 'failed' | 'none';
export interface NativeWorkspaceSnapshotFile { path: string; reason: string }
/** What one workspace root's snapshots hold for a preview, stated plainly by the dialog. */
export interface NativeWorkspaceSnapshotRoot {
  root: string;
  status: NativeWorkspaceSnapshotStatus;
  note?: string | null;
  /** A later turn ran commands with no complete pair of snapshots. */
  partial: boolean;
  skipped: NativeWorkspaceSnapshotFile[];
  skippedCount: number;
  /** Files the turn seems to have created that a restore will not delete, because it cannot be sure. */
  left: NativeWorkspaceSnapshotFile[];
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
  /** Approved commands that ran in the turn. */
  commands: NativeCheckpointCommand[];
  commandInspectionRequired: boolean;
  /** No root has a snapshot of this turn, so nothing commands changed is restored. */
  commandChangesExcluded: boolean;
  workspaceSnapshot?: { roots: NativeWorkspaceSnapshotRoot[] } | null;
}
