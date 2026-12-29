import type { Attachment, Context, LoadedMessageDto } from '@/types';
import type { ApiFailureKind, EngineEventEnvelope } from '@/shared';
import type { ControlRequestResult } from '@/hooks/controlRequestResult';

export interface ApiRecoveryStatus {
  phase: 'waiting' | 'compacting' | 'continuing' | 'failed';
  attempt: number;
  retryAt?: number;
  /** The failure being recovered from; absent for compaction the budget asked for. */
  kind?: ApiFailureKind;
  /** Automatic attempts allowed for this kind of failure. */
  maxAttempts?: number;
}

/**
 * The CLI retrying a failed API request on its own: its latest
 * `system/api_retry` event as it sent it, when that arrived, and when the
 * current run of retries began. The CLI reports nothing else until a request
 * gets through or it gives up, so this is all there is to show meanwhile.
 */
export interface ApiRetryStatus {
  event: Record<string, unknown>;
  receivedAt: number;
  since: number;
}

/** One entry of a `result` event's `modelUsage`: the limits of the model that ran. */
export interface ModelUsageEntry {
  contextWindow?: number;
  maxOutputTokens?: number;
}

/** How full the context is: the latest main-agent request's input, against the model's limits. */
export interface ContextWindowUsage {
  totalTokens: number;
  contextWindow: number;
  maxOutputTokens: number;
  /** How much of that input the provider served from its cache; absent when it said nothing. */
  cachedPromptTokens?: number;
  /** What the built-in agent's last request was made of: its token count split by size. */
  breakdown?: ContextBreakdown;
  /** How many more turns like the recent ones fit before the chat is summarized; absent when unknown. */
  turnsLeft?: number;
  /** The prompt size at which the chat is summarized; absent when the core sets none. */
  compactAt?: number;
}

/** One part of a request, as the core measured it. */
export type ContextPartId = 'system' | 'rules' | 'tools' | 'summary' | 'dialogue' | 'reasoning' | 'toolOutput';

export interface ContextBreakdown {
  parts: { id: ContextPartId; tokens: number }[];
  /** Images in the request: counted, not measured, so their share is spread over the text parts. */
  images: number;
}

/** Env API keys found when an auth error happened (AUTH_ERROR_DIAGNOSIS). */
export interface AuthDiagnosis {
  envApiKeys: string[];
  message: string;
}

/** The part of the Bridge the hook uses. */
export interface ChatStreamBridge {
  isConnected: boolean;
  send: (type: string, payload: Record<string, unknown>) => Promise<unknown>;
  subscribe: (type: string, handler: (message: IPCMessage) => void) => () => void;
}

export interface UseChatStreamOptions {
  sessionId?: string | null;
  /**
   * The id reserved for the chat an empty window is starting (its first send, a prewarm), or null
   * when none is. Read when a push arrives: an empty chat takes the pushes of that chat and of no
   * other. Left out, an empty chat takes anything but the chat the window just left.
   */
  startingSessionId?: () => string | null;
  /** Bridge taken from BridgeContext. Includes subscribe/send/isConnected. */
  bridge: ChatStreamBridge;
  /** Callback when a stream starts (for updating SessionContext state) */
  onStreamStart?: (messageId: string) => void;
  /** Callback when a stream ends */
  onStreamEnd?: (messageId: string) => void;
  /** Callback when an error occurs */
  onError?: (error: Error) => void;
  /** Callback when a system message is received */
  onSystemMessage?: (data: Record<string, unknown>) => void;
  /** Callback when a tool_use block starts (receives the tool name) */
  onToolUseStart?: (toolName: string) => void;
  /** Callback when the result of a slash command run via control_request arrives (#270) */
  onControlRequestResult?: (result: ControlRequestResult) => void;
}

export interface UseChatStreamReturn {
  messages: LoadedMessageDto[];
  isStreaming: boolean;
  streamingMessageId: string | null;
  error: Error | null;
  authDiagnosis: AuthDiagnosis | null;

  // Local message manipulation (does not send anything)
  /** Returns the locally added user UUID, or undefined for an empty message. */
  addUserMessage: (content: string, context?: Context[], attachments?: Attachment[], queueOnly?: boolean) => string | undefined;
  /** Echo a command with no assistant turn — for control_request commands (#270). */
  addCommandEcho: (content: string) => void;
  clearMessages: () => void;
  /** The transcript this window kept of the chat now shown ({@link Transcript}), in place of the one before it. */
  showMessages: (msgs: LoadedMessageDto[], usage: ContextWindowUsage | null) => void;
  loadMessages: (msgs: LoadedMessageDto[]) => void;
  prependOlderMessages: (msgs: LoadedMessageDto[]) => void;
  /** An older page of a built-in chat's journal, by its records rather than its rows. */
  prependNativeEvents: (sessionId: string, older: EngineEventEnvelope[]) => void;
  appendMessage: (message: LoadedMessageDto) => void;
  updateMessage: (id: string, updates: Partial<LoadedMessageDto>) => void;

  // Retry
  retry: (messageId: string) => void;

  // Streaming control
  /** Sets isStreaming = false. Sending over the bridge is ChatStreamContext's job. */
  stop: () => void;
  /** Surface a rejected bridge admission through the ordinary stream error UI. */
  reportSendError: (error: Error, userMessageId?: string, discard?: boolean) => void;
  /** Dismiss the stream error banner. */
  clearError: () => void;
  /** Reset all internal stream state (used by clear conversation, etc.) */
  resetStreamState: () => void;
  systemInit: Record<string, unknown> | null;
  contextWindowUsage: ContextWindowUsage | null;
  apiRecoveryStatus: ApiRecoveryStatus | null;
  /** Set while the CLI retries a failed API request; cleared once anything else arrives. */
  apiRetry: ApiRetryStatus | null;
}
