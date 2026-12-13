import { describe, it, expect } from 'vitest';
import {
  HARNESS_ACP_COMMANDS,
  HARNESS_IDS,
  HARNESS_INSTALL_HINTS,
  HARNESS_LABELS,
  HARNESS_NPM_PACKAGES,
  isAcpHarness,
  isHarnessId,
} from '../harness';

describe('harness', () => {
  it('runs every runtime but the built-in one and Claude Code over ACP', () => {
    expect(HARNESS_IDS.filter(isAcpHarness)).toEqual(['opencode', 'deepseek', 'codex']);
    expect(isAcpHarness('native')).toBe(false);
    expect(isAcpHarness('claude')).toBe(false);
    expect(isHarnessId('codex')).toBe(true);
    expect(isHarnessId('gpt')).toBe(false);
  });

  it('starts Codex with the ACP adapter published for it, installed from npm', () => {
    expect(HARNESS_LABELS.codex).toBe('Codex');
    expect(HARNESS_ACP_COMMANDS.codex).toEqual(['codex-acp']);
    expect(HARNESS_NPM_PACKAGES.codex).toBe('@agentclientprotocol/codex-acp');
    expect(HARNESS_INSTALL_HINTS.codex).toBe('npm install -g @agentclientprotocol/codex-acp');
  });
});
