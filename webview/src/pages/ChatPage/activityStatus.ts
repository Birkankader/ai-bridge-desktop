export type ActivityStatus = 'unknown' | 'permission' | 'retry' | 'queued' | 'sending' | 'streaming' | 'background' | null;

export function resolveActivityStatus(state: {
  connected: boolean; permission: boolean; recoveryPhase?: string;
  taskState?: string; busy: boolean; streaming: boolean; backgroundCount: number;
}): ActivityStatus {
  if (!state.connected) return 'unknown';
  if (state.permission) return 'permission';
  if (state.recoveryPhase && !['idle', 'failed'].includes(state.recoveryPhase)) return 'retry';
  if (state.taskState === 'queued') return 'queued';
  if (state.streaming) return 'streaming';
  if (state.busy || state.taskState === 'starting') return 'sending';
  return state.backgroundCount > 0 ? 'background' : null;
}
