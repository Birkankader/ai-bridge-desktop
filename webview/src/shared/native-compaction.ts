export type NativeCompactionStatus = 'queued' | 'running' | 'completed' | 'cancelled' | 'failed' | 'interrupted';

export interface NativeContextAccounting {
  messageCount: number;
  /** Exact UTF-8 serialization of {messages, tools?}; this is not a token count. */
  contextJsonBytes: number;
  /** Exact for this recorded tool catalogue; observation never performs discovery. */
  toolsetId?: string;
  toolsetSource?: 'last_request' | 'builtins';
  toolsetStale?: boolean;
  lastProviderUsage: null | {
    requestId: string;
    purpose: 'chat' | 'compaction';
    model: string;
    promptTokens: number | null;
    /** How much of the prompt the provider served from its cache; null when it does not say. */
    cachedPromptTokens?: number | null;
    completionTokens: number | null;
    seq: number;
  };
  /** Unknown in this milestone; never inferred from the model name. */
  contextLimitTokens: null;
}

export interface NativeCompactionOperation {
  compactionId: string;
  status: NativeCompactionStatus;
  sourceHeadSeq: number;
  coveredThroughSeq: number;
  beforeContextJsonBytes: number;
  afterContextJsonBytes?: number;
  summary?: string;
  error?: string;
  /** Absent in older journals; those were started by the user. `idle`: the chat was left alone. */
  trigger?: 'manual' | 'automatic' | 'threshold' | 'idle';
}

export interface NativeCompactionState {
  sessionId: string;
  journalSeq: number;
  accounting: NativeContextAccounting;
  operation: NativeCompactionOperation | null;
  canCompact: boolean;
  reason?: string;
}

export interface NativeCompactionPreview extends NativeCompactionState {
  previewId: string | null;
  expiresAt: string | null;
  coveredThroughSeq: number | null;
  compactedTurnCount: number;
  retainedTurnCount: number;
}
