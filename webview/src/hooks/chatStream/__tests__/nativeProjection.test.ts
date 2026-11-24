import { describe, expect, it } from 'vitest';
import { projectNativeEvent, projectNativeEvents, projectNativeHistory } from '../nativeProjection';
import { describeNativeToolStep } from '@/pages/ChatPage/message-renderers/stepSummary';
import { i18n } from '@/i18n';
import { isAutoContinuePrompt, OUTPUT_CONTINUE_PROMPT, type EngineEvent, type EngineEventEnvelope } from '@/shared';
import { LoadedMessageType, MessageRole } from '@/dto/common';
import type { LoadedMessageDto } from '@/types';

const frame = (seq: number, event: EngineEvent): EngineEventEnvelope => ({
  schemaVersion: 1, runtimeId: 'native', sessionId: 'session', runId: 'run', seq,
  timestamp: '2026-10-29T00:00:00.000Z', event,
});

describe('native resilience projection', () => {
  // E2: a journal written before the core refused them can hold arguments that are not an object.
  it('reads arguments that are null, a list or text as no arguments instead of failing', () => {
    const odd = (value: unknown) => value as Record<string, unknown>;
    let messages = projectNativeEvent([], frame(1, {
      type: 'tool_call', toolCallId: 'a', name: 'run_command', arguments: odd(null),
    }));
    messages = projectNativeEvent(messages, frame(2, {
      type: 'permission_requested', requestId: 'r', toolCallId: 'b', name: 'read_file',
      arguments: odd(['x']), preview: null,
    }));
    messages = projectNativeEvent(messages, frame(3, {
      type: 'tool_intent', toolCallId: 'c', name: 'edit_file', arguments: odd('text'), preview: null,
    }));
    const tools = messages.flatMap(message => message.nativeTool ? [message.nativeTool] : []);
    expect(tools.map(tool => tool.arguments)).toEqual([{}, {}, {}]);
    for (const tool of tools) expect(() => describeNativeToolStep({ tool })).not.toThrow();
  });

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
    expect(text).toContain(i18n.t('native.skillsListed', { ns: 'chat', number: 1 }));
    expect(text).not.toContain('release');
    expect(text).toContain(i18n.t('native.skillsSkipped', { ns: 'chat', files: 'huge' }));
  });

  it('drops the partial text of a reply that is sent again and says it is continuing', () => {
    let messages = projectNativeEvent([], frame(1, { type: 'text_delta', messageId: 'answer', text: 'half an' }));
    messages = projectNativeEvent(messages, frame(2, {
      type: 'provider_recovery', phase: 'waiting', purpose: 'chat', messageId: 'answer', kind: 'network',
      attempt: 1, delaySeconds: 2, retryAt: 1, message: 'Provider stream was interrupted.',
    }));
    expect(messages.find(message => message.uuid === 'answer')).toBeUndefined();
    expect(messages.find(message => message.uuid === 'native-wait-notice')?.message?.content)
      .toBe(i18n.t('native.recoveryNotice', { ns: 'chat', seconds: '2', attempt: '1' }));
    messages = projectNativeEvent(messages, frame(3, { type: 'text_delta', messageId: 'answer', text: 'whole' }));
    expect(messages.find(message => message.uuid === 'answer')?.message?.content).toBe('whole');
  });

  it('says why a connection failed, and what came instead of a model reply', () => {
    const notice = (messages: LoadedMessageDto[]) => messages.find(message => message.uuid === 'native-wait-notice')?.message?.content;
    const retry = i18n.t('native.retryConnection', { ns: 'chat', seconds: '2', attempt: '2' });
    const retried = (cause?: string | null) => notice(projectNativeEvent([], frame(1, {
      type: 'provider_retry', requestId: 'request', purpose: 'chat', attempt: 2, delaySeconds: 2, status: null, reason: 'connection', cause,
    })));
    expect(retried('dns')).toBe(`${retry} ${i18n.t('native.connectionCause.dns', { ns: 'chat' })}`);
    // A journal of an older release, a failure the core could not name, and a cause this window does not know.
    expect(retried()).toBe(retry);
    expect(retried(null)).toBe(retry);
    expect(retried('toString')).toBe(retry);

    // A request that waits for another request's 429 has not gone yet: no attempt is named.
    expect(notice(projectNativeEvent([], frame(1, {
      type: 'provider_retry', requestId: 'request', purpose: 'chat', attempt: 1, delaySeconds: 3, status: 429, reason: 'shared',
    })))).toBe('Provider 429 to another request · this one waits 3 s before it goes.');

    const waiting = i18n.t('native.recoveryNotice', { ns: 'chat', seconds: '4', attempt: '3' });
    const waited = (message: string, cause?: string | null) => notice(projectNativeEvent([], frame(1, {
      type: 'provider_recovery', phase: 'waiting', purpose: 'chat', messageId: null, kind: 'network',
      attempt: 3, delaySeconds: 4, retryAt: 1, message, cause,
    })));
    expect(waited('Provider connection failed (URL and credentials redacted): the address refused the connection.', 'refused'))
      .toBe(`${waiting} ${i18n.t('native.connectionCause.refused', { ns: 'chat' })}`);
    const page = 'Provider answered with a web page instead of a model reply. Check the endpoint address in the AI Bridge provider settings.';
    expect(waited(page)).toBe(`${waiting} ${page}`);
    expect(waited('Provider reported an error: Upstream model is restarting')).toBe(`${waiting} Upstream model is restarting`);
    expect(waited('Provider stream ended before a completed message. It broke off in a call to propose_task_plan.'))
      .toBe(`${waiting} ${i18n.t('native.recoveryBrokenCall', { ns: 'chat', tool: 'propose_task_plan' })}`);
    expect(waited('Provider stream ended before a completed message.')).toBe(waiting);
  });

  it('shows a long wait as one line at the end, which the next reply takes away', () => {
    let messages = projectNativeEvent([], frame(1, { type: 'assistant_message', messageId: 'first', text: 'Working.' }));
    let seq = 2;
    for (let attempt = 1; attempt <= 200; attempt += 1) {
      messages = projectNativeEvent(messages, frame(seq++, {
        type: 'provider_recovery', phase: 'waiting', purpose: 'chat', messageId: 'next', kind: 'rate',
        attempt, delaySeconds: 60, retryAt: 1, message: 'Provider returned HTTP 429.',
      }));
      messages = projectNativeEvent(messages, frame(seq++, {
        type: 'provider_retry', requestId: `request-${attempt}`, purpose: 'chat', attempt, delaySeconds: 5, status: 503, reason: 'http',
      }));
    }
    const notices = messages.filter(message => message.uuid === 'native-wait-notice');
    expect(notices).toHaveLength(1);
    expect(messages[messages.length - 1]).toBe(notices[0]);
    expect(notices[0].message?.content)
      .toBe(i18n.t('native.retryNotice', { ns: 'chat', status: '503', seconds: '5', attempt: '200' }));

    messages = projectNativeEvent(messages, frame(seq++, { type: 'assistant_message', messageId: 'next', text: 'Back.' }));
    expect(messages.find(message => message.uuid === 'native-wait-notice')).toBeUndefined();
    messages = projectNativeEvent(messages, frame(seq++, {
      type: 'provider_recovery', phase: 'waiting', purpose: 'chat', messageId: 'later', kind: 'network',
      attempt: 1, delaySeconds: 1, retryAt: 1, message: 'Provider stream was interrupted.',
    }));
    messages = projectNativeEvent(messages, frame(seq, { type: 'turn_ended', status: 'cancelled' }));
    expect(messages.find(message => message.uuid === 'native-wait-notice')).toBeUndefined();
  });

  it('still shows the attempts of a wait an older release recorded', () => {
    const messages = projectNativeEvent([], frame(1, {
      type: 'provider_recovery', phase: 'waiting', purpose: 'chat', messageId: 'answer', kind: 'network',
      attempt: 3, maxAttempts: 8, delaySeconds: 2, retryAt: 1, message: 'Provider stream was interrupted.',
    }));
    expect(messages[messages.length - 1]?.message?.content).toBe(i18n.t('native.recoveryNotice', { ns: 'chat', seconds: '2', attempt: '3' }));
  });

  it('adds no row when recovery stops: the error row and the banner say it', () => {
    const before = projectNativeEvent([], frame(1, { type: 'session_started' }));
    const after = projectNativeEvent(before, frame(2, {
      type: 'provider_recovery', phase: 'stopped', kind: 'network', attempts: 8, message: 'Provider stream was interrupted.',
    }));
    expect(after).toHaveLength(before.length);
  });

  it('says a turn waits for a sign-in, and takes the line back when the sign-in is done', () => {
    const waiting = projectNativeEvent([], frame(1, {
      type: 'provider_sign_in_needed', profileId: 'p', purpose: 'chat', message: 'Sign in to this provider again in Settings.',
    }));
    expect(waiting.find(row => row.uuid === 'native-wait-notice')?.message?.content)
      .toBe(i18n.t('native.signInNeeded', { ns: 'chat' }));
    const after = projectNativeEvent(waiting, frame(2, { type: 'provider_sign_in_finished', profileId: 'p' }));
    expect(after.find(row => row.uuid === 'native-wait-notice')).toBeUndefined();
  });

  it('shows the automatic continuation as a user row carrying the prompt the renderer recognizes', () => {
    const messages = projectNativeEvent([], frame(1, {
      type: 'auto_continue', messageId: 'continue', content: OUTPUT_CONTINUE_PROMPT, reason: 'output', attempt: 1, maxAttempts: 3,
    }));
    const row = messages.find(message => message.uuid === 'continue');
    expect(row?.type).toBe(LoadedMessageType.User);
    expect(isAutoContinuePrompt(row?.message?.content as string)).toBe(true);
  });

  it('shows a message the user wrote to a running child as one user row, also when the record is read again', () => {
    const event: EngineEvent = { type: 'steer_message', messageId: 'steer-1', content: 'use the other file' };
    let messages = projectNativeEvent([], frame(1, event));
    messages = projectNativeEvent(messages, frame(1, event));
    const rows = messages.filter(message => message.uuid === 'steer-1');
    expect(rows).toHaveLength(1);
    expect(rows[0].type).toBe(LoadedMessageType.User);
    expect(rows[0].message?.content).toBe('use the other file');
  });

  it('keeps an image send as its record for the bubble to draw, not as a name in the text', () => {
    const image = { type: 'image' as const, fileName: 'dot.png', mimeType: 'image/png', path: 'images/hash.png', sha256: 'h', bytes: 3 };
    const file = { type: 'file' as const, fileName: 'notes.txt', path: 'files/hash.txt', sha256: 'h', bytes: 3, sourcePath: '/work/notes.txt' };
    // A journal record of an earlier release may not say its type; it is still an image.
    const untyped = { fileName: 'old.png', mimeType: 'image/png', path: 'images/old.png', sha256: 'o', bytes: 3 };
    const messages = projectNativeEvent([], frame(1, {
      type: 'turn_started', messageId: 'image-turn', content: 'look', attachments: [image, file, untyped],
    }));
    const row = messages.find(message => message.uuid === 'image-turn');
    expect(row?.nativeImages).toEqual([image, untyped]);
    expect(row?.message?.content).toContain('notes.txt');
    expect(row?.message?.content).not.toContain('dot.png');
    // The journal keeps no bytes, so the row does not either.
    expect(JSON.stringify(row?.nativeImages)).not.toContain('base64');
  });

  it('replaces the optimistic bubble of an image send and leaves no name behind', () => {
    const optimistic = { type: LoadedMessageType.User, uuid: 'image-turn', message: { role: MessageRole.User, content: [{ type: 'image', source: { type: 'base64', media_type: 'image/png', data: 'AA==' } }] } } as unknown as LoadedMessageDto;
    const messages = projectNativeEvent([optimistic], frame(1, {
      type: 'turn_started', messageId: 'image-turn', content: '',
      attachments: [{ type: 'image', fileName: 'dot.png', mimeType: 'image/png', path: 'images/hash.png', sha256: 'h', bytes: 3 }],
    }));
    const rows = messages.filter(message => message.uuid === 'image-turn');
    expect(rows).toHaveLength(1);
    expect(rows[0].message?.content).toBe('');
    expect(rows[0].nativeImages).toHaveLength(1);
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

  it('names the team a message carried beside it, and never draws it as an image', () => {
    const messages = projectNativeEvent([], frame(1, {
      type: 'turn_started', messageId: 'team-turn', content: 'Build it',
      attachments: [{ type: 'team', id: 't1', name: 'GIS review', agents: ['postgis'], unavailable: [], maxParallel: 2 }],
    }));
    const row = messages.find(message => message.uuid === 'team-turn');
    expect(row?.message?.content).toBe(`Build it\n\n[${i18n.t('native.team.chip', { ns: 'chat', name: 'GIS review' })}]`);
    expect(row?.nativeImages).toBeUndefined();
    expect(row?.context).toBeUndefined();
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

  it('names an MCP call by its server while it runs, and by the id only in an older journal', () => {
    const route = { modelName: 'mcp_hash', serverId: 'server-id', configRevision: 'r', catalogueRevision: 'c', originalName: 'window_layout', inputSchemaSha256: 'h' };
    const name = (serverName?: string) => {
      const snapshot = projectNativeEvent([], frame(1, {
        type: 'toolset_snapshot', toolsetId: 'snapshot', definitions: [], mcp: [{ ...route, ...(serverName ? { serverName } : {}) }],
      }));
      return projectNativeEvent(snapshot, frame(2, { type: 'tool_call', toolCallId: 'call', name: 'mcp_hash', arguments: {} }))
        .find(message => message.uuid === 'native-tool:call')?.nativeTool?.name;
    };
    expect(name('Computer use')).toBe('Computer use · window_layout');
    expect(name()).toBe('window_layout · server-id');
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

  // A1: the core repaired a journal an older release broke and says so once, naming the kept file.
  it('says that the history was repaired, how many records were left out and where the old file is', () => {
    const messages = projectNativeEvent([], frame(7, {
      type: 'journal_repaired', leftOut: 2, keptAs: 'journal.before-repair-0123456789abcdef.jsonl',
    }));
    const note = messages.find(message => message.uuid === 'native-journal-repaired:7');
    expect(note?.type).toBe(LoadedMessageType.System);
    const text = String(note?.message?.content);
    expect(text).toContain(': 2.');
    expect(text).toContain('journal.before-repair-0123456789abcdef.jsonl');
  });

  // Item 3: part of the records an earlier run set aside could not be taken back; the file is kept.
  it('says how many set-aside records came back and which file keeps the rest', () => {
    const messages = projectNativeEvent([], frame(8, {
      type: 'held_records_kept', takenBack: 1, keptAs: 'journal.held.kept-0123456789abcdef.jsonl',
    }));
    const note = messages.find(message => message.uuid === 'native-held-records-kept:8');
    expect(note?.type).toBe(LoadedMessageType.System);
    const text = String(note?.message?.content);
    expect(text).toContain(': 1.');
    expect(text).toContain('journal.held.kept-0123456789abcdef.jsonl');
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

  it('gathers a running command\'s output on its tool and keeps the frames on the record', () => {
    let messages = projectNativeEvent([], frame(1, {
      type: 'tool_call', toolCallId: 'live', name: 'run_command', arguments: { command: 'make' },
    }));
    const delta = (seq: number, text: string, skippedBytes?: number) => frame(seq, {
      type: 'tool_output_delta', toolCallId: 'live', stream: 'stdout', text, ...(skippedBytes ? { skippedBytes } : {}),
    });
    messages = projectNativeEvent(messages, delta(2, 'one\n'));
    messages = projectNativeEvent(messages, delta(3, 'two\n', 5000));
    const tool = messages.find(message => message.uuid === 'native-tool:live')?.nativeTool;
    expect(tool?.status).toBe('running');
    expect(tool?.name).toBe('run_command');
    expect(tool?.liveOutput).toMatch(/^one\n.*5000.*\ntwo\n$/);
    const journal = messages.find(message => message.uuid === 'native-journal:session')?.nativeEvents ?? [];
    expect(journal.map(event => event.event.type)).toEqual(['tool_call', 'tool_output_delta', 'tool_output_delta']);
  });

  // E1: every piece of a reply arrives as a provider frame and as text; a chat that streams for days
  // kept both, each with the provider's original, in the window's memory.
  it('keeps the streaming records of a running chat short and draws the same rows as every record would', () => {
    const provider = { protocol: 'openai_chat_completions' as const, raw: { choices: [] } };
    const records: EngineEventEnvelope[] = [
      frame(1, { type: 'turn_started', messageId: 'u', content: 'Go' }),
      { ...frame(2, { type: 'provider_frame' }), provider },
      frame(3, { type: 'reasoning_delta', messageId: 'a', text: 'Think' }),
      { ...frame(4, { type: 'provider_frame' }), provider },
      frame(5, { type: 'reasoning_delta', messageId: 'a', text: 'ing' }),
      { ...frame(6, { type: 'provider_frame' }), provider },
      frame(7, { type: 'text_delta', messageId: 'a', text: 'Hel' }),
      { ...frame(8, { type: 'provider_frame' }), provider },
      frame(9, { type: 'text_delta', messageId: 'a', text: 'lo' }),
      frame(10, { type: 'tool_call', toolCallId: 'c', name: 'run_command', arguments: { command: 'make' } }),
      frame(11, { type: 'tool_output_delta', toolCallId: 'c', stream: 'stdout', text: 'one\n' }),
      frame(12, { type: 'tool_output_delta', toolCallId: 'c', stream: 'stdout', text: 'two\n' }),
      frame(13, { type: 'tool_output_delta', toolCallId: 'c', stream: 'stderr', text: 'warn\n' }),
    ];
    let live: LoadedMessageDto[] = [];
    for (const record of records) live = projectNativeEvent(live, record);
    const journal = live.find(message => message.uuid === 'native-journal:session');
    expect(journal?.nativeEventsShortened).toBe(true);
    expect(journal?.nativeEvents?.map(record => record.seq)).toEqual([1, 5, 8, 9, 10, 12, 13]);
    expect(journal?.nativeEvents?.some(record => 'provider' in record)).toBe(false);
    expect(journal?.nativeEvents?.find(record => record.seq === 12)?.event).toMatchObject({ text: 'one\ntwo\n' });
    const history = projectNativeHistory(records);
    const rows = (list: LoadedMessageDto[]) => list.filter(row => !row.uuid?.startsWith('native-journal:'));
    expect(rows(live)).toEqual(rows(history));
    expect(live.find(row => row.uuid === 'a')?.message?.content).toBe('Hello');
    // Reopened, the chat has every record as the journal holds it.
    expect(history.flatMap(row => row.nativeEvents ?? [])).toEqual(records);
    expect(history.some(row => row.nativeEventsShortened)).toBe(false);
  });

  it('ends a thought with how long it took, and a thought after the reply ends with the turn', () => {
    const at = (seq: number, seconds: number, event: EngineEvent): EngineEventEnvelope =>
      ({ ...frame(seq, event), timestamp: new Date(Date.UTC(2026, 9, 29, 0, 0, seconds)).toISOString() });
    const records: EngineEventEnvelope[] = [
      at(1, 0, { type: 'turn_started', messageId: 'u', content: 'Go' }),
      at(2, 1, { type: 'reasoning_delta', messageId: 'a', text: 'Plan' }),
      at(3, 4, { type: 'text_delta', messageId: 'a', text: 'Done.' }),
      at(4, 5, { type: 'reasoning_delta', messageId: 'b', text: '\n' }),
      at(5, 7, { type: 'turn_ended', status: 'completed' }),
    ];
    const thought = (list: LoadedMessageDto[], id: string) => {
      const row = list.find(message => message.uuid === `native-thinking:${id}`);
      const content = row?.message?.content;
      return { streaming: row?.isStreaming, block: Array.isArray(content) ? content[0] : undefined };
    };
    let live: LoadedMessageDto[] = [];
    for (const record of records) {
      live = projectNativeEvent(live, record);
      if (record.seq === 4) expect(thought(live, 'b').streaming).toBe(true);
    }
    const history = projectNativeHistory(records);
    for (const list of [live, history]) {
      expect(thought(list, 'a')).toEqual({ streaming: false, block: expect.objectContaining({ thinking: 'Plan', durationMillis: 3000 }) });
      expect(thought(list, 'b')).toEqual({ streaming: false, block: expect.objectContaining({ thinking: '\n', durationMillis: 2000 }) });
    }
  });

  it('projects a frame of records as one pass and the same as one at a time', () => {
    const records = [
      frame(1, { type: 'turn_started', messageId: 'u', content: 'Go' }),
      frame(2, { type: 'text_delta', messageId: 'a', text: 'Hi ' }),
      frame(3, { type: 'tool_call', toolCallId: 'c', name: 'read_file', arguments: { path: 'a' } }),
      frame(4, { type: 'text_delta', messageId: 'b', text: 'there' }),
      frame(4, { type: 'text_delta', messageId: 'b', text: 'there' }),
    ];
    let single: LoadedMessageDto[] = [];
    for (const record of records) single = projectNativeEvent(single, record);
    expect(projectNativeEvents([], records)).toEqual(single);
    expect(single.find(row => row.uuid === 'b')?.message?.content).toBe('there');
  });

  it('gives the same rows when React runs an updater twice with the same list', () => {
    const started = projectNativeEvent([], frame(1, { type: 'text_delta', messageId: 'a', text: 'half' }));
    const once = projectNativeEvent(started, frame(2, {
      type: 'provider_recovery', phase: 'waiting', purpose: 'chat', messageId: 'a', kind: 'network',
      attempt: 1, delaySeconds: 1, retryAt: 0, message: 'Provider stream was interrupted.',
    }));
    const twice = projectNativeEvent(started, frame(2, {
      type: 'provider_recovery', phase: 'waiting', purpose: 'chat', messageId: 'a', kind: 'network',
      attempt: 1, delaySeconds: 1, retryAt: 0, message: 'Provider stream was interrupted.',
    }));
    expect(twice).toEqual(once);
    // The list after a row was taken out still finds every row where it is.
    for (const list of [once, twice]) {
      const next = projectNativeEvent(list, frame(3, { type: 'text_delta', messageId: 'a', text: 'whole' }));
      expect(next.filter(row => row.uuid === 'a')).toHaveLength(1);
      expect(next.find(row => row.uuid === 'a')?.message?.content).toBe('whole');
      expect(next.find(row => row.uuid === 'native-journal:session')?.nativeEvents?.map(record => record.seq)).toEqual([1, 2, 3]);
    }
  });
});
