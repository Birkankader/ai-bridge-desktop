import { describe, expect, it } from 'vitest';
import { AUTO_CONTINUE_PROMPT, OUTPUT_CONTINUE_PROMPT, classifyApiFailure } from '@/shared';
import { LoadedMessageType } from '../../../dto/common';
import { isLimitErrorMessage, type LoadedMessageDto } from '../../../types';
import { foldApiRetries } from '../foldApiRetries';
import { isAutoContinueMessage } from '../message-renderers/utils/autoContinue';

const SOCKET = 'API Error: The socket connection was closed unexpectedly. For more information, pass `verbose: true` in the second argument to fetch()';
const user = (uuid: string, text: string) => ({ type: LoadedMessageType.User, uuid, message: { role: 'user', content: text } } as unknown as LoadedMessageDto);
const reply = (uuid: string, text: string) => ({ type: LoadedMessageType.Assistant, uuid, message: { role: 'assistant', content: [{ type: 'text', text }] } } as unknown as LoadedMessageDto);
const failure = (uuid: string, text = SOCKET, extra: Record<string, unknown> = {}) => ({
  type: LoadedMessageType.Assistant, uuid, isApiErrorMessage: true, error: 'unknown',
  message: { role: 'assistant', content: [{ type: 'text', text }] }, ...extra,
} as unknown as LoadedMessageDto);
const resume = (uuid: string) => user(uuid, AUTO_CONTINUE_PROMPT);
const shape = (messages: LoadedMessageDto[]) => messages.map(m => m.apiRetryCount ? `${m.uuid}×${m.apiRetryCount}` : m.uuid);

describe('foldApiRetries', () => {
  it('folds a run of failed retries into the last error, keeping the resume that led on', () => {
    const messages = [user('u', 'build it'), failure('e1'), resume('r1'), failure('e2'), resume('r2'), failure('e3'), resume('r3'), reply('a', 'done')];
    expect(shape(foldApiRetries(messages))).toEqual(['u', 'e3×3', 'r3', 'a']);
  });

  it('returns the same list when there is nothing to fold', () => {
    const messages = [user('u', 'build it'), reply('p', 'partial'), failure('e1'), resume('r1'), reply('a', 'done')];
    expect(foldApiRetries(messages)).toBe(messages);
  });

  it('keeps an attempt that streamed part of a reply', () => {
    const messages = [failure('e1'), resume('r1'), reply('p', 'partial'), failure('e2'), resume('r2'), failure('e3')];
    expect(shape(foldApiRetries(messages))).toEqual(['e1', 'r1', 'p', 'e3×2']);
  });

  it('does not fold failures that are not retried or that a typed message separates', () => {
    const billing = [failure('b1', 'Credit balance is too low', { error: 'billing_error' }), resume('r1'), failure('b2', 'Credit balance is too low', { error: 'billing_error' })];
    expect(foldApiRetries(billing)).toBe(billing);
    const typed = [failure('e1'), user('t', 'continue please'), failure('e2')];
    expect(foldApiRetries(typed)).toBe(typed);
  });

  it("folds a harness's rate limits as temporary failures, not as Claude usage-limit notices", () => {
    // The ACP bridge marks them with the provider's error type and no 429 status.
    const rate = (uuid: string) => failure(uuid, 'API Error: DeepSeek Harness: Internal error: turn failed: Rate limit reached', { error: 'rate_limit_error' });
    const messages = [rate('e1'), resume('r1'), rate('e2')];
    expect(isLimitErrorMessage(messages[0])).toBe(false);
    expect(shape(foldApiRetries(messages))).toEqual(['e2×2']);
  });

  it('keeps each output-limit failure, which recovery compacts rather than retries, and reads its resume as a notice', () => {
    const OUTPUT = "API Error: Claude's response exceeded the 8192 output token maximum. To configure this behavior, set the CLAUDE_CODE_MAX_OUTPUT_TOKENS environment variable.";
    const cut = (uuid: string) => failure(uuid, OUTPUT, { error: 'max_output_tokens' });
    const messages = [cut('e1'), user('r1', OUTPUT_CONTINUE_PROMPT), cut('e2')];
    expect(classifyApiFailure(OUTPUT, 'max_output_tokens')).toBe('output');
    expect(isAutoContinueMessage(messages[1])).toBe(true);
    expect(foldApiRetries(messages)).toBe(messages);
  });

  it('never mutates the entries it folds', () => {
    const last = failure('e2');
    const messages = [failure('e1'), resume('r1'), last];
    foldApiRetries(messages);
    expect(last.apiRetryCount).toBeUndefined();
  });
});
