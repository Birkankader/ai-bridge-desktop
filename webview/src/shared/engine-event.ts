import type { NativeTeamRecord } from './native-teams';
import type { NativeMemoryOutcomeEntry, NativeMemoryRecalledEntry, NativeMemorySavedEntry, NativeMemoryWaitingEntry } from './native-memory';
import { isAcpHarness } from './harness';
import type { CanvasKind } from './canvas-notes';

/** AI Bridge owns this protocol. Provider frames remain separate, unmodified data. */
export type EngineEvent =
  | { type: 'session_started' }
  | { type: 'turn_started'; messageId: string; content: string; /** Who started the turn when it was not the user at a window: `goal`, `headless`. */ origin?: string; attachments?: Array<{ type?: 'image' | 'file'; fileName: string; mimeType?: string; path: string; sha256: string; bytes: number; sourcePath?: string; encoding?: string } | NativeTeamRecord> }
  | { type: 'text_delta'; messageId: string; text: string }
  /** The model's thinking while it streams. The same text is on the `assistant_message` it belongs to. */
  | { type: 'reasoning_delta'; messageId: string; text: string }
  | { type: 'assistant_message'; messageId: string; text: string; reasoning?: string }
  | { type: 'tool_call'; toolCallId: string; name: string; arguments: Record<string, unknown> }
  | { type: 'permission_requested'; requestId: string; toolCallId: string; name: string; arguments: Record<string, unknown>; preview: unknown }
  | { type: 'permission_resolved'; requestId: string; toolCallId: string; approved: boolean; network?: boolean }
  | { type: 'permission_granted'; requestId: string; toolCallId: string; name: string; preview: unknown; scope: 'session' | 'rule' | 'setting' | 'mode' | 'commandLine' | 'saved' | 'memory'; rule?: string; network?: boolean }
  | { type: 'permission_rule_notice'; message: string }
  | { type: 'tool_started'; toolCallId: string; name: string }
  /** A running command's output as it comes, a few frames a second. `skippedBytes` were left out before `text`; the saved file has them. */
  | { type: 'tool_output_delta'; toolCallId: string; stream: 'stdout' | 'stderr'; text: string; skippedBytes?: number }
  | { type: 'tool_result'; toolCallId: string; name: string; content: unknown; isError: boolean; outcome?: 'completed' | 'error' | 'not_started' | 'unknown' | 'terminated'; mcp?: import('./native-mcp').NativeMcpToolIdentity }
  | { type: 'mcp_response'; serverId: string; configRevision: string; catalogueRevision?: string; toolCallId?: string; method: string; raw: unknown }
  | { type: 'mcp_script_call'; toolCallId: string; name: string; content: unknown; isError: boolean; outcome: string; mcp?: import('./native-mcp').NativeMcpToolIdentity }
  | { type: 'mcp_uncertain'; toolCallId: string; serverId: string; serverName: string; originalToolName: string; configRevision: string; message: string }
  | { type: 'mcp_server_skipped'; serverId: string; serverName: string; message: string }
  | { type: 'mcp_reconnected'; serverId: string; serverName: string }
  | { type: 'toolset_snapshot'; toolsetId: string; definitions: unknown[]; mcp: import('./native-mcp').NativeMcpToolRoute[] }
  | { type: 'usage'; usage: unknown; requestId?: string; purpose?: 'chat' | 'compaction' | 'sampling' }
  | { type: 'provider_frame'; requestId?: string; purpose?: 'chat' | 'compaction' | 'sampling' }
  /** Elapsed time of one native chat request while computer use was available. */
  | { type: 'computer_use_timing'; requestId: string | null; modelMs: number; firstFrameMs: number | null; ok: boolean }
  | { type: 'provider_request'; requestId: string; purpose: 'chat' | 'compaction' | 'sampling'; protocol?: NativeProviderProtocol; model: string; messageCount: number; contextJsonBytes: number; toolsetId?: string; lowEffort?: true }
  /** `cause` says why a connection failed, when the core could tell: `dns`, `refused`, `timeout`, `certificate`, `tls`, `closed` or `unreachable`. */
  /** `shared`: the request has not gone yet; another request to the gateway got HTTP 429, and `attempt` is the one about to go. */
  | { type: 'provider_retry'; requestId: string; purpose: string; attempt: number; delaySeconds: number; status: number | null; reason: 'http' | 'connection' | 'shared'; cause?: string | null }
  /** Something a gateway did that the reply survived. On record only; `provider.raw` holds a frame that could not be read. */
  | { type: 'provider_anomaly'; requestId: string; purpose: string; kind: string }
  /** Automatic recovery from a failure the provider's own retries gave up on, or a stream that broke off. `messageId` is the reply whose partial text was discarded. */
  | { type: 'provider_recovery'; phase: 'waiting'; purpose: 'chat' | 'compaction'; messageId: string | null; kind: string; attempt: number; maxAttempts?: number; delaySeconds: number; retryAt: number; message: string; cause?: string | null }
  | { type: 'provider_recovery'; phase: 'stopped'; kind: string; attempts: number; message: string }
  /** The sign-in of this profile is over and only the user can renew it. The turn waits, and goes on after the sign-in. */
  | { type: 'provider_sign_in_needed'; profileId: string; purpose: string; message: string }
  | { type: 'provider_sign_in_finished'; profileId: string }
  /** The app's own request to go on after a reply was cut off by the output limit or stopped by the provider's content filter. */
  /** The app asked the model to go on: after a cut-off or filtered reply, or for the missing sections of a child's report. */
  | { type: 'auto_continue'; messageId: string; content: string; reason: 'output' | 'filter' | 'report' | 'cut' | 'tool_text' | 'open_plan' | 'verify'; attempt: number; maxAttempts?: number }
  // A message the user wrote to a running child, read at its next step.
  | { type: 'steer_message'; messageId: string; content: string }
  /** The prompt this chat set when its context last started over. It stays in front of the history until the next summary. */
  | { type: 'prompt_prefix'; messages: unknown[] }
  /** No summary could make the context fit, so this turn sends long tool results cut. The journal keeps them whole. */
  | { type: 'context_trimmed'; maxToolResultBytes: number; reason: string }
  | { type: 'prompt_context'; rules: Array<{ path: string; bytes: number; truncated: boolean }>; skipped: Array<{ path: string; reason: string }>; skills?: Array<{ name: string; description: string }>; skippedSkills?: Array<{ name: string; reason: string }> }
  | { type: 'response_truncated'; messageId: string; message: string }
  | { type: 'turn_budget_exhausted'; message: string }
  | { type: 'goal_set'; goalId: string; objective: string; status: string; turnsUsed: number; maxTurns?: number }
  | { type: 'goal_updated'; goalId: string; status: string; turnsUsed?: number; maxTurns?: number; reason?: string | null }
  | { type: 'plan_updated'; steps: Array<{ step: string; status: 'pending' | 'in_progress' | 'done' }> }
  /** `write_plan` replaced the chat's plan document (`plan.md` in the chat's folder). */
  | { type: 'plan_saved'; bytes: number; sha256: string }
  /** `canvas_write` or `canvas_edit` changed a document of the chat's canvas (`canvas.json` in its folder). */
  | { type: 'canvas_updated'; canvasId: string; title: string; kind: CanvasKind; version: number; by: 'agent' }
  | { type: 'model_switched'; profileId: string; profileName: string; protocol: NativeProviderProtocol; model: string }
  | { type: 'compaction_started'; compactionId: string; sourceHeadSeq: number; coveredThroughSeq: number; beforeContextJsonBytes: number; trigger?: 'manual' | 'automatic' | 'threshold' | 'idle' }
  | { type: 'compaction_committed'; compactionId: string; sourceHeadSeq: number; coveredThroughSeq: number; previousCompactionId: string | null; sourceContextSha256: string; summary: string; beforeContextJsonBytes: number; afterContextJsonBytes: number; compactedTurnCount: number; retainedTurnCount: number; trigger?: 'manual' | 'automatic' | 'threshold' | 'idle' }
  | { type: 'compaction_finished'; compactionId: string; status: 'cancelled' | 'failed'; error?: string; trigger?: 'manual' | 'automatic' | 'threshold' | 'idle' }
  /** `early`: made by the app for steps that ran before their reply broke off (`early_step`); no reply holds it. */
  | { type: 'provider_message'; message: unknown; early?: true }
  /**
   * One step of a computer-use `run_steps` call that ran while the model still wrote the rest of the call.
   * `toolCallId` names the steps of one reply and is the app's own; `raw` is the server's answer.
   */
  | { type: 'early_step'; phase: 'started' | 'finished' | 'not_run' | 'lost'; toolCallId: string; name: string; number: number; step: unknown; text?: string; roundTripMs?: number; raw?: unknown; reason?: string }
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
      systemMessage?: string | null; stderrSummary?: string | null; stdoutSummary?: string | null
      /** The turn started this hook and did not wait for it (`"async": true`): it decides nothing. */
      background?: boolean
      /** One of the app's own hooks found this, by its id; `command` is then `ai-bridge:<id>`. */
      appHook?: string | null }
  | { type: 'hook_notice'; message: string }
  /**
   * An older release had written records under a `seq` already used, so the chat could not open: they
   * were left out, and the file as it was is kept in the chat's folder as `keptAs`.
   */
  | { type: 'journal_repaired'; leftOut: number; keptAs: string }
  /**
   * Records an earlier run could not save were set aside, and part of that file could not be read or
   * did not continue the chat: `takenBack` of them came back, and the file as it was is kept in the
   * chat's folder as `keptAs`.
   */
  | { type: 'held_records_kept'; takenBack: number; keptAs: string }
  /** A card was declined at once because nobody could answer it (a goal with no window, a headless run). */
  | { type: 'unattended_decline'; toolCallId: string; name: string; target: string }
  /** The first built-in turn in this folder: its rule files, which are part of the prompt. */
  | { type: 'project_rules_notice'; files: string[] }
  /**
   * Entries were saved to a project's memory without an approval card: by the agent's `set_memory`
   * (`chat`), or by the app from a command that failed and was then fixed (`harness`). Each can be
   * taken back with UNDO_NATIVE_MEMORY_ENTRY. `waiting`: what the app made of a turn that read
   * something from outside the project (`curate`), left for the user to approve and not saved.
   */
  | { type: 'memory_saved'; source: 'chat' | 'harness' | 'curate'; entries: NativeMemorySavedEntry[]; waiting?: NativeMemoryWaitingEntry[] }
  /** Entries of memory the app delivered to the model because they match what is happening. */
  | { type: 'memory_recall'; reasons: string[]; entries: NativeMemoryRecalledEntry[] }
  /** How the command recalled notes were given for went when it ran again; counted in `uses.json`, never shown in the chat. */
  | { type: 'memory_outcome'; entries: NativeMemoryOutcomeEntry[] }
  /** The same call, or cycle of calls, came back `times` times in a row with the same results; the app noted it to the model. */
  | { type: 'repeated_calls'; names: string[]; times: number; toolCallIds: string[]; notice: number }
  /** This chat was made from an exported file; the records before this one came from there. */
  | { type: 'chat_imported'; sourceSessionId: string; exportedAt: string | null }
  /** A `UserPromptSubmit` hook blocked this turn's prompt; the turn is left out of the model's view. */
  | { type: 'prompt_blocked'; messageId: string }
  /** `code` names an error the window need not show: `previous_run_interrupted` closes a run the
   *  app did not end (a stop, a quit); the model is told on its own. */
  | { type: 'error'; message: string; code?: string }
  /**
   * The chat's last turn was taken back: to send its message again (`regenerate`, `edit`), or because
   * the user stopped it before the model answered anything and its message went back to the composer
   * (`stopped`). Every record of that run stays in the journal and leaves the model's view.
   */
  | { type: 'turn_withdrawn'; messageId: string; withdrawnRunId: string; reason: 'regenerate' | 'edit' | 'stopped' }
  | { type: 'checkpoint_recorded'; checkpointId: string; mutationId: string; toolCallId: string }
  | { type: 'checkpoint_restore_started'; restoreId: string; checkpointId: string }
  /** The oldest per-turn workspace snapshots of this chat were removed to keep its disk use bounded. */
  | { type: 'workspace_snapshot_pruned'; runs: string[]; reason: 'turns' | 'size' }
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

/**
 * A tool call's arguments as the cards read them. The core now answers a call whose arguments are not
 * an object as the model's mistake, but a journal from before can hold `null`, a list or text there;
 * those read as no arguments rather than failing the whole chat each time it opens.
 */
export function toolArguments(value: unknown): Record<string, unknown> {
  return value !== null && typeof value === 'object' && !Array.isArray(value)
    ? value as Record<string, unknown>
    : {};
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
  | 'oauth'
  | 'unknown'
  | 'none';

/** The issuer details of a profile that signs in. Never a client secret: the core refuses other fields. */
export interface NativeProviderOAuth {
  authorizationUrl?: string;
  tokenUrl?: string;
  deviceAuthorizationUrl?: string;
  clientId?: string;
  scopes?: string;
}

/** One named provider profile as the settings, the picker and the provider events see it: never
 * the stored credential, only whether one is available. */
export interface NativeProviderProfile {
  id: string;
  name: string;
  protocol: NativeProviderProtocol;
  endpoint: string;
  model: string;
  credentialSource: 'stored' | 'environment' | 'oauth';
  environmentVariable?: string;
  /** Sign-in details, for `credentialSource: 'oauth'`. The tokens are never here. */
  oauth?: NativeProviderOAuth;
  /** A credential is available: for a profile that signs in, it is signed in. */
  hasApiKey: boolean;
  /** Where the key really is, so Settings states the truth; the webview translates the code.
   * Optional because a journal written by an earlier version has no location. */
  credentialLocation?: NativeCredentialLocation;
  /** The key is in the provider file on a host that has Windows Credential Manager. */
  canMoveKeyToStore?: boolean;
  /** A number an older release stored in the profile, or none. It limits nothing: a turn has no request limit. */
  requestBudget?: number | null;
  /** The user's own number. The window in use is `effectiveContextWindow`. */
  contextWindow?: number | null;
  /** The working budget the user set: the automatic summary starts there at the latest. Absent or null means `effectiveCompactAt`'s default. */
  compactAt?: number | null;
  /** The working budget in use: `compactAt`, else the core's default. */
  effectiveCompactAt?: number;
  imageInput: boolean;
  /** Names of process environment variables passed to approved commands; values are never stored. */
  commandEnv: string[];
  /** Sent as `reasoning_effort` by an OpenAI-compatible profile; absent means the provider's default. */
  reasoningEffort?: NativeReasoningEffort;
  /** Sent on each request. Never the credential: the core refuses the headers that would carry it. */
  headers?: Record<string, string>;
  /** Merged into an OpenAI-compatible request body; the core refuses the conversation's own keys. */
  extraBody?: Record<string, unknown>;
  /** A cheaper model for titles and commit messages; absent means the profile's own model answers them. */
  sideModel?: string;
  /** Summaries go to the side model too. */
  summariesUseSideModel?: boolean;
  /** The model `search_code` indexes a project with; absent means the tool is not offered. */
  embeddingModel?: string;
  /** The model the composer's microphone sends speech to (`<base>/audio/transcriptions`); absent means no microphone. */
  transcriptionModel?: string;
  /** The language spoken into the microphone, an ISO 639-1 code; absent means the model hears it. */
  transcriptionLanguage?: string;
  /** False turns off the per-chat `prompt_cache_key` and session headers. Absent means on. */
  promptCacheKey?: boolean;
  /** The window this profile's model uses, and where it comes from. Absent means unknown. */
  effectiveContextWindow?: number;
  contextWindowSource?: 'user' | 'gateway' | 'default';
  /** What the gateway's model list said about this model, known only for this run of the app. */
  modelCapabilities?: NativeModelCapabilities;
}

export type NativeReasoningEffort = 'low' | 'high' | 'max';

export interface NativeModelCapabilities {
  contextWindow?: number | null;
  maxOutputTokens?: number | null;
  imageInput?: boolean | null;
  reasoning?: boolean | null;
}

/**
 * `GET_NATIVE_MODELS`: the models to offer. When the gateway could not give a list, `source` is
 * `default`, `models` holds the default model and `error` says why.
 */
export interface NativeModelList {
  models: string[];
  source?: 'gateway' | 'default';
  error?: string;
}

/** `GET_CODE_INDEXES`: the `search_code` indexes on this computer, one a project, and their bytes in all. */
export interface CodeIndexList {
  indexes: Array<{
    id: string;
    name: string;
    model: string;
    paths: string[];
    updatedAt: string;
    pieces: number;
    bytes: number;
  }>;
  bytes: number;
}

/**
 * The provider file: every named profile plus the active one. The active profile's fields are also
 * mirrored at the top level, which is the selection a new chat starts from.
 */
export interface NativeProviderFile extends NativeProviderProfile {
  schemaVersion?: number;
  activeProfileId: string;
  profiles: NativeProviderProfile[];
  /** The endpoint a new profile starts on, which the user never typed. */
  defaultEndpoint?: string;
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

/** The optional formatter after an edit, from the global `native-formatter.json`. */
export interface NativeFormatterFile {
  enabled: boolean;
  extensions: string[];
  command: string;
  /** The file could not be used, so no formatter runs until the next save. */
  notice?: string;
}

export type NativeWebSearchProvider = 'serper' | 'exa' | 'parallel' | 'tinyfish' | 'firecrawl' | 'tavily' | 'searxng';
export type NativeWebSearchScraper = 'builtin' | 'firecrawl' | 'tavily' | 'serper' | 'off';
export type NativeWebSearchReranker = 'local' | 'jina' | 'cohere' | 'off';
export type NativeWebSearchService = NativeWebSearchProvider | 'jina' | 'cohere';

export interface NativeWebSearchFile {
  /** `auto` asks the free services in turn and needs no key. */
  provider: NativeWebSearchProvider | 'auto' | 'off';
  /** Tried when the provider fails or finds nothing. */
  fallback?: NativeWebSearchProvider | null;
  scraper: NativeWebSearchScraper;
  reranker: NativeWebSearchReranker;
  /** The user's own SearXNG instance. */
  searxngUrl?: string | null;
  /** Which services hold a key; never a key itself. */
  keys: Record<NativeWebSearchService, boolean>;
  /** Whether the chosen provider holds a key. */
  hasKey: boolean;
  keyLocation: 'windows_credential_manager' | 'file_private' | 'unknown';
  /** The settings file could not be read or named an unknown provider; search is off. */
  notice?: string | null;
}

/** What the Settings "Test search" action reports. */
export interface NativeWebSearchTest {
  status: string;
  provider: NativeWebSearchProvider;
  results: number;
  pagesRead: number;
  notes: string[];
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

/**
 * What an OpenCode, DeepSeek or Codex chat cannot do, whatever is advertised: REWIND_CODE and FORK_SESSION
 * refuse a harness conversation (the core's table says the same).
 */
const ACP_UNSUPPORTED: ReadonlySet<keyof EngineCapabilities> = new Set(['rewind', 'fork']);

/** Never enable a native control before its UI is implemented, even with a newer core. */
export function engineCapabilitiesFor(runtimeId: string, advertised?: unknown): EngineCapabilities {
  const record = advertised && typeof advertised === 'object' ? advertised as Record<string, unknown> : {};
  const acp = isAcpHarness(runtimeId);
  return Object.fromEntries(Object.entries(NATIVE_CAPABILITIES).map(([key, nativeDefault]) => {
    if (acp && ACP_UNSUPPORTED.has(key as keyof EngineCapabilities)) return [key, false];
    const value = typeof record[key] === 'boolean'
      ? record[key]
      : runtimeId === 'native' ? nativeDefault : true;
    return [key, value];
  })) as EngineCapabilities;
}
