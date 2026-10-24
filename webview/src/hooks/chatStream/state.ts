import { useState, type Dispatch, type SetStateAction } from 'react';
import type { LoadedMessageDto } from '@/types';
import type { ApiRecoveryStatus, ApiRetryStatus, AuthDiagnosis, ContextWindowUsage } from './types';

/** The hook's React state: what a render shows. */
export interface ChatStreamState {
  apiRecoveryStatus: ApiRecoveryStatus | null;
  apiRetry: ApiRetryStatus | null;
  messages: LoadedMessageDto[];
  isStreaming: boolean;
  streamingMessageId: string | null;
  error: Error | null;
  authDiagnosis: AuthDiagnosis | null;
  systemInit: Record<string, unknown> | null;
  contextWindowUsage: ContextWindowUsage | null;
}

/** The setters of {@link ChatStreamState}. React keeps each one stable for the hook's lifetime. */
export interface ChatStreamSetters {
  setApiRecoveryStatus: Dispatch<SetStateAction<ApiRecoveryStatus | null>>;
  setApiRetry: Dispatch<SetStateAction<ApiRetryStatus | null>>;
  setMessages: Dispatch<SetStateAction<LoadedMessageDto[]>>;
  setIsStreaming: Dispatch<SetStateAction<boolean>>;
  setStreamingMessageId: Dispatch<SetStateAction<string | null>>;
  setError: Dispatch<SetStateAction<Error | null>>;
  setAuthDiagnosis: Dispatch<SetStateAction<AuthDiagnosis | null>>;
  setSystemInit: Dispatch<SetStateAction<Record<string, unknown> | null>>;
  setContextWindowUsage: Dispatch<SetStateAction<ContextWindowUsage | null>>;
}

export function useChatStreamState(): { state: ChatStreamState; set: ChatStreamSetters } {
  const [apiRecoveryStatus, setApiRecoveryStatus] = useState<ApiRecoveryStatus | null>(null);
  const [apiRetry, setApiRetry] = useState<ApiRetryStatus | null>(null);
  const [messages, setMessages] = useState<LoadedMessageDto[]>([]);
  const [isStreaming, setIsStreaming] = useState(false);
  const [streamingMessageId, setStreamingMessageId] = useState<string | null>(null);
  const [error, setError] = useState<Error | null>(null);
  const [authDiagnosis, setAuthDiagnosis] = useState<AuthDiagnosis | null>(null);
  const [systemInit, setSystemInit] = useState<Record<string, unknown> | null>(null);
  const [contextWindowUsage, setContextWindowUsage] = useState<ContextWindowUsage | null>(null);
  return {
    state: {
      apiRecoveryStatus, apiRetry, messages, isStreaming, streamingMessageId, error, authDiagnosis, systemInit, contextWindowUsage,
    },
    set: {
      setApiRecoveryStatus, setApiRetry, setMessages, setIsStreaming, setStreamingMessageId, setError, setAuthDiagnosis,
      setSystemInit, setContextWindowUsage,
    },
  };
}
