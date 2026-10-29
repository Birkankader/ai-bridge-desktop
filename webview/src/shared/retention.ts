/** Read-only inventory of retained child worktree packages. Deletion is one explicit package at a time. */
export interface RetainedTaskPackage {
  worktreeId: string;
  sourceCwd: string;
  taskId: string;
  childSessionId: string;
  preparedAt: string | null;
  bytes: number;
  savedChanges: boolean;
  state: 'ready' | 'incomplete' | 'invalid';
  error?: string | null;
}

export interface RetainedTasks {
  packages: RetainedTaskPackage[];
  totalBytes: number;
}
