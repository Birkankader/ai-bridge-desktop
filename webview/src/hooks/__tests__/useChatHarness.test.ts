import { describe, expect, it } from 'vitest';
import { agentName, resolveChatHarness } from '../useChatHarness';

describe('resolveChatHarness', () => {
  it('keeps the harness a listed chat started on, whatever is configured now', () => {
    expect(resolveChatHarness({ harness: 'deepseek' }, 'claude')).toBe('deepseek');
    expect(resolveChatHarness({}, 'deepseek')).toBe('claude');
  });

  it('starts a chat with no transcript on the configured harness, else the built-in one', () => {
    expect(resolveChatHarness(null, 'opencode')).toBe('opencode');
    expect(resolveChatHarness(undefined, 'not-a-harness')).toBe('native');
  });
});

describe('agentName', () => {
  it('keeps "Claude" for Claude Code and uses product names otherwise', () => {
    expect(agentName('claude')).toBe('Claude');
    expect(agentName('deepseek')).toBe('DeepSeek Harness');
    expect(agentName('opencode')).toBe('OpenCode');
  });
});
