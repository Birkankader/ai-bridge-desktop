import { describe, it, expect, expectTypeOf } from 'vitest';
import * as facade from '@/hooks/useChatStream';
import type {
  ApiRecoveryStatus, ApiRetryStatus, LoadedMessage, UseChatStreamOptions, UseChatStreamReturn,
} from '@/hooks/useChatStream';
import { useChatStream as fromHooksIndex } from '@/hooks';
import type { Attachment, Context, LoadedMessageDto } from '@/types';
import type { ApiFailureKind } from '@/shared';

describe('useChatStream facade', () => {
  it('exports the hook as its only runtime value, the same function hooks/index re-exports', () => {
    expect(Object.keys(facade)).toEqual(['useChatStream']);
    expect(fromHooksIndex).toBe(facade.useChatStream);
  });

  it('keeps the public type surface', () => {
    expectTypeOf<LoadedMessage>().toEqualTypeOf<LoadedMessageDto>();
    expectTypeOf(facade.useChatStream).parameters.toEqualTypeOf<[UseChatStreamOptions]>();
    expectTypeOf(facade.useChatStream).returns.toEqualTypeOf<UseChatStreamReturn>();
    expectTypeOf<keyof UseChatStreamOptions>().toEqualTypeOf<
      'bridge' | 'sessionId' | 'startingSessionId' | 'onStreamStart' | 'onStreamEnd' | 'onError' | 'onSystemMessage' | 'onToolUseStart' | 'onControlRequestResult'
    >();
    expectTypeOf<keyof UseChatStreamOptions['bridge']>().toEqualTypeOf<'isConnected' | 'send' | 'subscribe'>();
    expectTypeOf<keyof UseChatStreamReturn>().toEqualTypeOf<
      | 'messages' | 'isStreaming' | 'streamingMessageId' | 'error' | 'authDiagnosis'
      | 'addUserMessage' | 'addCommandEcho' | 'clearMessages' | 'showMessages' | 'loadMessages' | 'prependOlderMessages' | 'prependNativeEvents'
      | 'appendMessage' | 'updateMessage' | 'retry' | 'stop' | 'reportSendError' | 'clearError'
      | 'resetStreamState' | 'systemInit' | 'contextWindowUsage' | 'apiRecoveryStatus' | 'apiRetry'
    >();
    expectTypeOf<UseChatStreamReturn['addUserMessage']>().toEqualTypeOf<
      (content: string, context?: Context[], attachments?: Attachment[], queueOnly?: boolean) => string | undefined
    >();
    expectTypeOf<UseChatStreamReturn['authDiagnosis']>().toEqualTypeOf<{ envApiKeys: string[]; message: string } | null>();
    expectTypeOf<UseChatStreamReturn['contextWindowUsage']>().toEqualTypeOf<
      {
        totalTokens: number;
        contextWindow: number;
        maxOutputTokens: number;
        cachedPromptTokens?: number;
        breakdown?: {
          parts: { id: 'system' | 'rules' | 'tools' | 'summary' | 'dialogue' | 'reasoning' | 'toolOutput'; tokens: number }[];
          images: number;
        };
        turnsLeft?: number;
        compactAt?: number;
      } | null
    >();
    expectTypeOf<ApiRecoveryStatus>().toEqualTypeOf<{
      phase: 'waiting' | 'compacting' | 'continuing' | 'failed';
      attempt: number;
      retryAt?: number;
      kind?: ApiFailureKind;
      maxAttempts?: number;
    }>();
    expectTypeOf<ApiRetryStatus>().toEqualTypeOf<{ event: Record<string, unknown>; receivedAt: number; since: number }>();
  });
});
