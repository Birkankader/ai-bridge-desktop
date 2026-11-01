import { describe, expect, it } from 'vitest';
import { projectNativeEvent } from '../nativeProjection';
import { describeNativeToolStep } from '@/pages/ChatPage/message-renderers/stepSummary';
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
      skills: [{ name: 'release', description: 'Tag a release' }],
      skippedSkills: [{ name: 'huge', reason: 'budget' }],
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
    expect(text).toContain(i18n.t('native.skillsLoaded', { ns: 'chat', files: 'release' }));
    expect(text).toContain(i18n.t('native.skillsSkipped', { ns: 'chat', files: 'huge' }));
    expect(text).toContain('dot.png');
  });

  it('keeps a text file attachment as a chip and names it beside the message', () => {
    const messages = projectNativeEvent([], frame(1, {
      type: 'turn_started', messageId: 'attached', content: 'look at this',
      attachments: [{
        type: 'file', fileName: 'notes.txt', path: 'files/hash.txt', sha256: 'h',
        bytes: 3, sourcePath: '/work/notes.txt', encoding: 'utf-8',
      }],
    }));
    const row = messages.find(message => message.uuid === 'attached');
    expect(row?.message?.content).toContain('notes.txt');
    // The chip points at where the user picked the file; the stored copy stays in the journal.
    expect(row?.context).toEqual([{ type: 'file', path: '/work/notes.txt', content: 'notes.txt' }]);
  });

  it('shows one quiet row for a recorded revert', () => {
    const messages = projectNativeEvent([], frame(1, {
      type: 'native_apply', applyId: 'revert-1', kind: 'file_revert',
      files: [{ path: '/repo/revert-me.txt', displayPath: 'revert-me.txt', fileLevel: true, beforeText: 'a\n', afterText: 'a\n' }],
    }));
    expect(messages.some(message => message.message?.content === i18n.t('native.reverted', { ns: 'chat', path: 'revert-me.txt' }))).toBe(true);
  });

  it('marks a native tool call that never returned as unknown when the turn ends', () => {
    const started = projectNativeEvent([], frame(1, {
      type: 'tool_call', toolCallId: 'call', name: 'read_file', arguments: { path: 'a.ts' },
    }));
    const ended = projectNativeEvent(started, frame(2, { type: 'turn_ended', status: 'cancelled' }));
    expect(ended.find(message => message.uuid === 'native-tool:call')?.nativeTool?.status).toBe('unknown');
  });

  it('draws a call the turn ended under as "List ." with "No result", not as still listing', () => {
    // Stop pressed while a PreToolUse hook ran: the call was announced, no result ever came.
    let messages = projectNativeEvent([], frame(1, {
      type: 'tool_call', toolCallId: 'stopped', name: 'list_files', arguments: { path: '.' },
    }));
    messages = projectNativeEvent(messages, frame(2, { type: 'turn_ended', status: 'cancelled' }));
    const tool = messages.find(message => message.uuid === 'native-tool:stopped')?.nativeTool;
    expect(tool?.status).toBe('unknown');
    const step = describeNativeToolStep({ tool: tool!, workingDirectory: null });
    expect(step.sentence).toBe('listBase');
    expect(step.target).toBe('.');
    expect(step.result).toEqual({ kind: 'noResult' });
  });

  it('keeps the rule that allowed a command on its row, and shows an unreadable rules file', () => {
    let messages = projectNativeEvent([], frame(1, {
      type: 'permission_granted', requestId: 'request', toolCallId: 'rule-call',
      name: 'run_command', preview: {}, scope: 'rule', rule: 'cargo test',
    }));
    messages = projectNativeEvent(messages, frame(2, {
      type: 'tool_result', toolCallId: 'rule-call', name: 'run_command',
      content: { exitCode: 0 }, isError: false,
    }));
    expect(messages.find(message => message.uuid === 'native-tool:rule-call')?.nativeTool?.allowedByRule).toBe('cargo test');
    messages = projectNativeEvent(messages, frame(3, {
      type: 'permission_rule_notice', message: 'native-permission-rules.json could not be read',
    }));
    expect(messages.some(message => typeof message.message?.content === 'string'
      && message.message.content.includes('could not be read'))).toBe(true);
  });

  const command = (toolCallId: string, content: Record<string, unknown>, extra: Partial<Extract<EngineEvent, { type: 'tool_result' }>> = {}) => {
    let messages = projectNativeEvent([], frame(1, {
      type: 'tool_call', toolCallId, name: 'run_command', arguments: { command: 'cargo test' },
    }));
    messages = projectNativeEvent(messages, frame(2, {
      type: 'tool_result', toolCallId, name: 'run_command', content, isError: false, ...extra,
    }));
    return messages.find(message => message.uuid === `native-tool:${toolCallId}`)?.nativeTool;
  };

  it('takes a command status from the command exit result, not the call wrapper', () => {
    // The real run_command result of `cargo test` exiting 1: the execution itself returned Ok.
    expect(command('failed', { exitCode: 1, success: false, termination: null })?.status).toBe('error');
    expect(command('done', { exitCode: 0, success: true, termination: null })?.status).toBe('done');
    // Only a command's own success field is read.
    const other = projectNativeEvent([], frame(1, {
      type: 'tool_call', toolCallId: 'edit', name: 'edit_file', arguments: { path: 'a.ts' },
    }));
    const edited = projectNativeEvent(other, frame(2, {
      type: 'tool_result', toolCallId: 'edit', name: 'edit_file', content: { success: false }, isError: false,
    }));
    expect(edited.find(message => message.uuid === 'native-tool:edit')?.nativeTool?.status).toBe('done');
  });

  it('keeps unknown, terminated, not started and declined command outcomes', () => {
    expect(command('unknown', { exitCode: null, success: false, termination: 'unknown' }, { outcome: 'unknown' })?.status).toBe('unknown');
    expect(command('terminated', { exitCode: null, success: false, termination: 'terminated' }, { outcome: 'terminated' })?.status).toBe('unknown');
    expect(command('not-started', { exitCode: null, success: false, termination: null }, { outcome: 'not_started' })?.status).toBe('not_started');
    let messages = projectNativeEvent([], frame(1, {
      type: 'tool_call', toolCallId: 'declined', name: 'run_command', arguments: { command: 'rm -rf build' },
    }));
    messages = projectNativeEvent(messages, frame(2, { type: 'permission_resolved', requestId: 'permission', toolCallId: 'declined', approved: false }));
    messages = projectNativeEvent(messages, frame(3, {
      type: 'tool_result', toolCallId: 'declined', name: 'run_command',
      content: { exitCode: null, success: false, termination: 'declined' }, isError: true,
    }));
    expect(messages.find(message => message.uuid === 'native-tool:declined')?.nativeTool?.status).toBe('declined');
  });
});
