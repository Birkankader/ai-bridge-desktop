/** AI Bridge owns this protocol. Provider frames remain separate, unmodified data. */
export type EngineEvent =
  | { type: 'session_started' }
  | { type: 'turn_started'; messageId: string; content: string; /** Who started the turn when it was not the user: `goal`. */ origin?: string; attachments?: Array<{ type?: 'image' | 'file'; fileName: string; mimeType?: string; path: string; sha256: string; bytes: number; sourcePath?: string; encoding?: string }> }
  | { type: 'text_delta'; messageId: string; text: string }
  | { type: 'assistant_message'; messageId: string; text: string }
  | { type: 'tool_call'; toolCallId: string; name: string; arguments: Record<string, unknown> }
  | { type: 'permission_requested'; requestId: string; toolCallId: string; name: string; arguments: Record<string, unknown>; preview: unknown }
  | { type: 'permission_resolved'; requestId: string; toolCallId: string; approved: boolean; network?: boolean }
  | { type: 'permission_granted'; requestId: string; toolCallId: string; name: string; preview: unknown; scope: 'session' | 'rule' | 'setting' | 'mode'; rule?: string; network?: boolean }
  | { type: 'permission_rule_notice'; message: string }
  | { type: 'tool_started'; toolCallId: string; name: string }
  | { type: 'tool_result'; toolCallId: string; name: string; content: unknown; isError: boolean; outcome?: 'completed' | 'error' | 'not_started' | 'unknown' | 'terminated'; mcp?: import('./native-mcp').NativeMcpToolIdentity }
  | { type: 'mcp_response'; serverId: string; configRevision: string; catalogueRevision?: string; toolCallId?: string; method: string; raw: unknown }
  | { type: 'mcp_uncertain'; toolCallId: string; serverId: string; serverName: string; originalToolName: string; configRevision: string; message: string }
  | { type: 'toolset_snapshot'; toolsetId: string; definitions: unknown[]; mcp: import('./native-mcp').NativeMcpToolRoute[] }
  | { type: 'usage'; usage: unknown; requestId?: string; purpose?: 'chat' | 'compaction' | 'sampling' }
  | { type: 'provider_frame'; requestId?: string; purpose?: 'chat' | 'compaction' | 'sampling' }
  | { type: 'provider_request'; requestId: string; purpose: 'chat' | 'compaction' | 'sampling'; protocol?: NativeProviderProtocol; model: string; messageCount: number; contextJsonBytes: number; toolsetId?: string }
  | { type: 'provider_retry'; requestId: string; purpose: string; attempt: number; delaySeconds: number; status: number | null; reason: 'http' | 'connection' }
  /** Automatic recovery from a failure the provider's own retries gave up on, or a stream that broke off. `messageId` is the reply whose partial text was discarded. */
  | { type: 'provider_recovery'; phase: 'waiting'; purpose: 'chat' | 'compaction'; messageId: string | null; kind: string; attempt: number; maxAttempts?: number; delaySeconds: number; retryAt: number; message: string }
  | { type: 'provider_recovery'; phase: 'stopped'; kind: string; attempts: number; message: string }
  /** The app's own request to go on after a reply was cut off by the output limit. */
  | { type: 'auto_continue'; messageId: string; content: string; reason: 'output'; attempt: number; maxAttempts?: number }
  | { type: 'prompt_context'; rules: Array<{ path: string; bytes: number; truncated: boolean }>; skipped: Array<{ path: string; reason: string }>; skills?: Array<{ name: string; description: string }>; skippedSkills?: Array<{ name: string; reason: string }> }
  | { type: 'response_truncated'; messageId: string; message: string }
  | { type: 'turn_budget_exhausted'; message: string }
  | { type: 'goal_set'; goalId: string; objective: string; status: string; turnsUsed: number; maxTurns?: number }
  | { type: 'goal_updated'; goalId: string; status: string; turnsUsed?: number; maxTurns?: number; reason?: string | null }
  | { type: 'plan_updated'; steps: Array<{ step: string; status: 'pending' | 'in_progress' | 'done' }> }
  | { type: 'model_switched'; profileId: string; profileName: string; protocol: NativeProviderProtocol; model: string }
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
  | { type: 'hook_run'; hookEvent: string; command: string; matcher: string | null
      decision: 'pass' | 'allow' | 'ask' | 'deny' | 'block' | 'error' | 'cancelled'
      reason?: string | null; exitCode?: number | null; durationMs: number
      timedOut: boolean; context?: boolean; warning?: string | null; toolCallId?: string | null
      systemMessage?: string | null; stderrSummary?: string | null; stdoutSummary?: string | null }
  | { type: 'hook_notice'; message: string }
  /** A `UserPromptSubmit` hook blocked this turn's prompt; the turn is left out of the model's view. */
  | { type: 'prompt_blocked'; messageId: string }
  | { type: 'error'; message: string }
  | { type: 'checkpoint_recorded'; checkpointId: string; mutationId: string; toolCallId: string }
  | { type: 'checkpoint_restore_started'; restoreId: string; checkpointId: string }
  | { type: 'checkpoint_restore_finished'; restoreId: string; checkpointId: string; status: import('./native-checkpoint').NativeRestoreStatus; files: import('./native-checkpoint').NativeRestoreFile[]; message: string }
  | { type: 'native_apply'; applyId: string; kind: 'task_result' | 'file_revert'; taskId?: string; label?: string; message?: string; files: Array<{ path: string; displayPath?: string; fileLevel?: boolean; beforeText?: string | null; afterText?: string | null; status?: string }> }
  | { type: 'native_apply_finished'; applyId: string; kind: 'task_result' | 'file_revert'; status: string; applied?: string[]; files?: Array<{ path: string; status?: string }>; error?: string | null; message?: string }
  | { type: 'turn_ended'; status: 'completed' | 'failed' | 'cancelled' | 'budget_exhausted' };

export interface EngineEventEnvelope {
  schemaVersion: 1;
  runtimeId: 'native';
  sessionId: string;
  runId: string;
  seq: number;
  timestamp: string;
  event: EngineEvent;
  provider?: { protocol: NativeProviderProtocol; requestId?: string; eventName?: string; raw: unknown };
}

export function isEngineEventEnvelope(value: unknown): value is EngineEventEnvelope {
  if (!value || typeof value !== 'object') return false;
  const record = value as Partial<EngineEventEnvelope>;
  return record.schemaVersion === 1 && record.runtimeId === 'native'
    && typeof record.sessionId === 'string' && typeof record.runId === 'string'
    && Number.isSafeInteger(record.seq) && typeof record.timestamp === 'string'
    && !!record.event && typeof record.event.type === 'string';
}

/** The documented provider protocols the built-in agent can speak. */
export type NativeProviderProtocol = 'openai_chat_completions' | 'anthropic_messages';

/** Where a stored provider credential really is. `unknown` is a store that could not be read. */
export type NativeCredentialLocation =
  | 'windows_credential_manager'
  | 'file_private'
  | 'file_profile'
  | 'environment'
  | 'unknown'
  | 'none';

/** One named provider profile as the settings, the picker and the provider events see it: never
 * the stored credential, only whether one is available. */
export interface NativeProviderProfile {
  id: string;
  name: string;
  protocol: NativeProviderProtocol;
  endpoint: string;
  model: string;
  credentialSource: 'stored' | 'environment';
  environmentVariable?: string;
  hasApiKey: boolean;
  /** Where the key really is, so Settings states the truth; the webview translates the code.
   * Optional because a journal written by an earlier version has no location. */
  credentialLocation?: NativeCredentialLocation;
  /** The key is in the provider file on a host that has Windows Credential Manager. */
  canMoveKeyToStore?: boolean;
  requestBudget: number;
  contextWindow?: number | null;
  imageInput: boolean;
  /** Names of process environment variables passed to approved commands; values are never stored. */
  commandEnv: string[];
}

/**
 * The provider file: every named profile plus the active one. The active profile's fields are also
 * mirrored at the top level, which is the selection a new chat starts from.
 */
export interface NativeProviderFile extends NativeProviderProfile {
  schemaVersion?: number;
  activeProfileId: string;
  profiles: NativeProviderProfile[];
}

/**
 * The global web search choice as Settings sees it: the provider, whether a key resolves and where
 * a key would live. It never carries the key itself.
 */
export interface NativeSystemPromptFile {
  /** The text in use: the user's edit, or the default when there is none. */
  text: string;
  defaultText: string;
  custom: boolean;
  /** The file could not be used; the default is in use until the next save. */
  notice?: string | null;
}

export interface NativeWebSearchFile {
  provider: 'exa' | 'tavily' | 'off';
  hasKey: boolean;
  keyLocation: 'windows_credential_manager' | 'file_private' | 'unknown';
  /** The settings file could not be read or named an unknown provider; search is off. */
  notice?: string | null;
}

/** The profile and model one chat's next request uses, as the loaded session reports it. */export interface NativeChatModel {
  profileId: string;
  profileName: string;
  protocol: NativeProviderProtocol;
  model: string;
  imageInput: boolean;
  contextWindow?: number | null;
  /** The chat's saved profile no longer exists; sending is refused until a model is picked. */
  choiceMissing: boolean;
}

/** These controls describe implemented native capabilities, independently of Claude/ACP. */
export const NATIVE_CAPABILITIES = {
  streaming: true, read: true, search: true, edit: true, command: true, history: true, stop: true,
  rewind: true, fork: true, compaction: true, mcp: true, delegation: true, attachments: false,
  modelSwitch: true,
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
