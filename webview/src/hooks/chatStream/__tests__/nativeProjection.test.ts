import { describe, expect, it } from 'vitest';
import { projectNativeEvent } from '../nativeProjection';
import { i18n } from '@/i18n';
import type { EngineEvent, EngineEventEnvelope } from '@/shared';

const frame = (seq: number, event: EngineEvent): EngineEventEnvelope => ({
  schemaVersion: 1, runtimeId: 'native', sessionId: 'session', runId: 'run', seq,
  timestamp: '2026-10-29T00:00:00.000Z', event,
});

describe('native resilience projection', () => {
  it('shows retry, truncation and budget notices without adding them to provider history', () => {
    let messages = projectNativeEvent([], frame(1, {
      type: 'provider_retry', requestId: 'request', purpose: 'chat', attempt: 1,
      delaySeconds: 23, status: 429, reason: 'http',
    }));
    messages = projectNativeEvent(messages, frame(2, {
      type: 'response_truncated', messageId: 'answer', message: 'cut off',
    }));
    messages = projectNativeEvent(messages, frame(3, {
      type: 'turn_budget_exhausted', message: 'budget',
    }));
    messages = projectNativeEvent(messages, frame(4, {
      type: 'prompt_context',
      rules: [{ path: '/workspace/AGENTS.md', bytes: 42, truncated: false }],
      skipped: [{ path: '/workspace/CLAUDE.md', reason: 'symbolic links are not followed' }],
    }));
    messages = projectNativeEvent(messages, frame(5, {
      type: 'turn_started', messageId: 'image-turn', content: 'look',
      attachments: [{ fileName: 'dot.png', mimeType: 'image/png', path: 'images/hash.png', sha256: 'h', bytes: 3 }],
    }));
    const text = messages.map(message => typeof message.message?.content === 'string' ? message.message.content : '').join('\n');
    expect(text).toContain(i18n.t('native.retryNotice', { ns: 'chat', status: '429', seconds: '23', attempt: '1' }));
    expect(text).toContain(i18n.t('native.responseTruncated', { ns: 'chat' }));
    expect(text).toContain(i18n.t('native.budgetExhausted', { ns: 'chat' }));
    expect(text).toContain('/workspace/AGENTS.md');
    expect(text).toContain('symbolic links are not followed');
    expect(text).toContain('dot.png');
  });
});
