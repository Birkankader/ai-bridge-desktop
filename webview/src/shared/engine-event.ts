/** AI Bridge owns this protocol. Provider frames remain separate, unmodified data. */
export type EngineEvent =
  | { type: 'session_started' }
  | { type: 'turn_started'; messageId: string; content: string; attachments?: Array<{ fileName: string; mimeType: string; path: string; sha256: string; bytes: number }> }
  | { type: 'text_delta'; messageId: string; text: string }
  | { type: 'assistant_message'; messageId: string; text: string }
  | { type: 'tool_call'; toolCallId: string; name: string; arguments: Record<string, unknown> }
  | { type: 'permission_requested'; requestId: string; toolCallId: string; name: string; arguments: Record<string, unknown>; preview: unknown }
  | { type: 'permission_resolved'; requestId: string; toolCallId: string; approved: boolean }
  | { type: 'permission_granted'; requestId: string; toolCallId: string; name: string; preview: unknown; scope: 'session' }
  | { type: 'tool_started'; toolCallId: string; name: string }
  | { type: 'tool_result'; toolCallId: string; name: string; content: unknown; isError: boolean; outcome?: 'completed' | 'error' | 'not_started' | 'unknown' | 'terminated'; mcp?: import('./native-mcp').NativeMcpToolIdentity }
  | { type: 'mcp_response'; serverId: string; configRevision: string; catalogueRevision?: string; toolCallId?: string; method: string; raw: unknown }
  | { type: 'mcp_uncertain'; toolCallId: string; serverId: string; serverName: string; originalToolName: string; configRevision: string; message: string }
  | { type: 'toolset_snapshot'; toolsetId: string; definitions: unknown[]; mcp: import('./native-mcp').NativeMcpToolRoute[] }
  | { type: 'usage'; usage: unknown; requestId?: string; purpose?: 'chat' | 'compaction' | 'sampling' }
  | { type: 'provider_frame'; requestId?: string; purpose?: 'chat' | 'compaction' | 'sampling' }
  | { type: 'provider_request'; requestId: string; purpose: 'chat' | 'compaction' | 'sampling'; model: string; messageCount: number; contextJsonBytes: number; toolsetId?: string }
  | { type: 'provider_retry'; requestId: string; purpose: string; attempt: number; delaySeconds: number; status: number | null; reason: 'http' | 'connection' }
  | { type: 'prompt_context'; rules: Array<{ path: string; bytes: number; truncated: boolean }>; skipped: Array<{ path: string; reason: string }> }
  | { type: 'response_truncated'; messageId: string; message: string }
  | { type: 'turn_budget_exhausted'; message: string }
  | { type: 'plan_updated'; steps: Array<{ step: string; status: 'pending' | 'in_progress' | 'done' }> }
  | { type: 'compaction_started'; compactionId: string; sourceHeadSeq: number; coveredThroughSeq: number; beforeContextJsonBytes: number; trigger?: 'manual' | 'automatic' | 'threshold' }
  | { type: 'compaction_committed'; compactionId: string; sourceHeadSeq: number; coveredThroughSeq: number; previousCompactionId: string | null; sourceContextSha256: string; summary: string; beforeContextJsonBytes: number; afterContextJsonBytes: number; compactedTurnCount: number; retainedTurnCount: number; trigger?: 'manual' | 'automatic' | 'threshold' }
  | { type: 'compaction_finished'; compactionId: string; status: 'cancelled' | 'failed'; error?: string; trigger?: 'manual' | 'automatic' | 'threshold' }
  | { type: 'provider_message'; message: unknown }
  | { type: 'delegation_started'; group: import('./native-delegation').NativeTaskGroup }
  | { type: 'delegation_group_updated'; group: import('./native-delegation').NativeTaskGroup }
  | { type: 'delegation_task_accepted'; task: import('./native-delegation').NativeTask; prompt: string; context: string; provider: NativeProviderProfile; roots: string[]; delegation: import('./native-delegation').NativeDelegationMetadata }
  | { type: 'delegation_task_updated'; task: import('./native-delegation').NativeTask }
  | { type: 'delegation_worktree_prepared'; worktreeId: string; receipt: import('./native-delegation').NativeWorktreePreparedReceipt; taskId?: string; childSessionId?: string; childRunId?: string }
  | { type: 'delegation_worktree_result'; worktreeId: string; receipt: import('./native-delegation').NativeWorktreeResultReceipt; taskId?: string; childSessionId?: string; childRunId?: string }
  | { type: 'delegation_results'; deliveryId: string; mode: 'tool' | 'automatic'; receiptIds: string[]; results: import('./native-delegation').NativeTask[] }
  | { type: 'delegation_recovered_results'; sourceRootRunId: string; receiptIds: string[]; results: import('./native-delegation').NativeTask[] }
  | { type: 'delegation_child_notice'; taskId: string; childSessionId: string; childRunId: string; sourceSeq: number; sourceEventSha256: string; message: string }
  | { type: 'delegation_uncertain'; taskId: string; childSessionId: string; childRunId: string; sourceSeq: number; sourceEventSha256: string; message: string }
  | { type: 'delegation_effect_uncertain'; toolCallId: string; message: string }
  | { type: 'delegation_finished'; group: import('./native-delegation').NativeTaskGroup }
  | { type: 'tool_intent'; toolCallId: string; name: string; arguments: Record<string, unknown>; preview: unknown }
  | { type: 'error'; message: string }
  | { type: 'checkpoint_recorded'; checkpointId: string; mutationId: string; toolCallId: string }
  | { type: 'checkpoint_restore_started'; restoreId: string; checkpointId: string }
  | { type: 'checkpoint_restore_finished'; restoreId: string; checkpointId: string; status: import('./native-checkpoint').NativeRestoreStatus; files: import('./native-checkpoint').NativeRestoreFile[]; message: string }
  | { type: 'turn_ended'; status: 'completed' | 'failed' | 'cancelled' | 'budget_exhausted' };

export interface EngineEventEnvelope {
  schemaVersion: 1;
  runtimeId: 'native';
  sessionId: string;
  runId: string;
  seq: number;
  timestamp: string;
  event: EngineEvent;
  provider?: { protocol: 'openai_chat_completions'; requestId?: string; eventName?: string; raw: unknown };
}

export function isEngineEventEnvelope(value: unknown): value is EngineEventEnvelope {
  if (!value || typeof value !== 'object') return false;
  const record = value as Partial<EngineEventEnvelope>;
  return record.schemaVersion === 1 && record.runtimeId === 'native'
    && typeof record.sessionId === 'string' && typeof record.runId === 'string'
    && Number.isSafeInteger(record.seq) && typeof record.timestamp === 'string'
    && !!record.event && typeof record.event.type === 'string';
}

export interface NativeProviderProfile {
  protocol: 'openai_chat_completions';
  endpoint: string;
  model: string;
  credentialSource: 'stored' | 'environment';
  environmentVariable?: string;
  hasApiKey: boolean;
  requestBudget: number;
  contextWindow?: number | null;
  imageInput: boolean;
}

/** These controls describe implemented native capabilities, independently of Claude/ACP. */
export const NATIVE_CAPABILITIES = {
  streaming: true, read: true, search: true, edit: true, command: true, history: true, stop: true,
  rewind: true, fork: true, compaction: true, mcp: true, delegation: true, attachments: false,
  modelSwitch: false,
} as const;

export type EngineCapabilities = { [Key in keyof typeof NATIVE_CAPABILITIES]: boolean };

/** Never enable a native control before its UI is implemented, even with a newer core. */
export function engineCapabilitiesFor(runtimeId: string, advertised?: unknown): EngineCapabilities {
  const record = advertised && typeof advertised === 'object' ? advertised as Record<string, unknown> : {};
  return Object.fromEntries(Object.entries(NATIVE_CAPABILITIES).map(([key, nativeDefault]) => {
    const value = typeof record[key] === 'boolean'
      ? record[key]
      : runtimeId === 'native' ? nativeDefault : true;
    return [key, value];
  })) as EngineCapabilities;
}
