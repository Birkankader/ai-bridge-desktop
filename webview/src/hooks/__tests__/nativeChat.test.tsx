import { act, renderHook } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { MessageType, NATIVE_CAPABILITIES, engineCapabilitiesFor, isAcpHarness, type EngineEvent, type EngineEventEnvelope } from '@/shared';
import { useChatStream } from '@/hooks/useChatStream';
import { projectNativeHistory } from '../chatStream/nativeProjection';
import { createMockBridge, installRafStub } from './chatStreamHarness';
import { resolveChatHarness } from '../useChatHarness';
import type { LoadedMessageDto } from '@/types';

const raf = installRafStub();
const withoutJournal = (rows: LoadedMessageDto[]) => rows.filter(row => !row.uuid?.startsWith('native-journal:'));

function envelope(seq: number, event: EngineEvent): EngineEventEnvelope {
  return { schemaVersion: 1, runtimeId: 'native', sessionId: 'native-session', runId: 'run-1', seq,
    timestamp: '2026-10-28T12:00:00Z', event };
}

describe('native chat over IPC', () => {
  it('streams, displays tools, ends and reloads, the reload with the original unknown provider data', () => {
    const { bridge, emit } = createMockBridge();
    const ended = vi.fn();
    const { result } = renderHook(() => useChatStream({ bridge, sessionId: 'native-session', onStreamEnd: ended }));
    act(() => { result.current.addUserMessage('Read the file'); });
    const events = [
      envelope(1, { type: 'turn_started', messageId: 'native-user', content: 'Read the file' }),
      envelope(2, { type: 'text_delta', messageId: 'native-assistant', text: 'I will ' }),
      envelope(3, { type: 'text_delta', messageId: 'native-assistant', text: 'read it.' }),
      envelope(4, { type: 'assistant_message', messageId: 'native-assistant', text: 'I will read it.' }),
      envelope(5, { type: 'tool_call', toolCallId: 'tool-1', name: 'read_file', arguments: { path: 'file.ts' } }),
      envelope(6, { type: 'tool_result', toolCallId: 'tool-1', name: 'read_file', content: { text: 'export {}' }, isError: false }),
      { ...envelope(7, { type: 'provider_frame' }), provider: { protocol: 'openai_chat_completions' as const,
        raw: { unknown_future_field: { retained: true }, choices: [] } } },
      envelope(8, { type: 'usage', usage: { prompt_tokens: 20, completion_tokens: 4 } }),
      envelope(9, { type: 'turn_ended', status: 'completed' }),
    ];
    act(() => { events.forEach(frame => emit(MessageType.ENGINE_EVENT, { ...frame })); });
    expect(result.current.isStreaming).toBe(false);
    expect(ended).toHaveBeenCalledTimes(1);
    expect(result.current.messages.filter(message => message.type === 'user')).toHaveLength(1);
    expect(result.current.messages.some(message => message.isStreaming)).toBe(false);
    expect(result.current.messages.find(message => message.uuid === 'native-assistant')?.message?.content).toBe('I will read it.');
    expect(result.current.messages.find(message => message.uuid === 'native-tool:tool-1')?.nativeTool).toMatchObject({
      name: 'read_file', status: 'done', result: { text: 'export {}' },
    });
    // The running chat joined the two pieces of the reply and keeps the frame without the provider's
    // original; the journal it reloads from has every record as it was.
    const journal = result.current.messages.find(message => message.uuid === 'native-journal:native-session');
    expect(journal?.nativeEventsShortened).toBe(true);
    expect(journal?.nativeEvents?.map(frame => frame.seq)).toEqual([1, 3, 4, 5, 6, 7, 8, 9]);
    expect(journal?.nativeEvents?.[1].event).toEqual({ type: 'text_delta', messageId: 'native-assistant', text: 'I will read it.' });
    expect(journal?.nativeEvents?.[5]).not.toHaveProperty('provider');
    const reloaded = projectNativeHistory(events);
    expect(reloaded.flatMap(message => message.nativeEvents ?? [])).toEqual(events);
    expect(withoutJournal(reloaded)).toEqual(withoutJournal(result.current.messages));
    expect(bridge.send).not.toHaveBeenCalled();
  });

  it('prepends an older page like one pass over the journal, also in the middle of a live turn', () => {
    const { bridge, emit } = createMockBridge();
    const { result } = renderHook(() => useChatStream({ bridge, sessionId: 'native-session' }));
    const snapshot = envelope(2, { type: 'toolset_snapshot', toolsetId: 't', definitions: [],
      mcp: [{ modelName: 'mcp_a', serverId: 's', serverName: 'Server', originalName: 'a' }] as never });
    const older = [
      envelope(1, { type: 'turn_started', messageId: 'u1', content: 'First' }),
      snapshot,
      envelope(3, { type: 'goal_set', goalId: 'g', objective: 'Ship', status: 'active', turnsUsed: 0 }),
      envelope(4, { type: 'plan_updated', steps: [{ step: 'old', status: 'done' }] }),
      envelope(5, { type: 'prompt_context', rules: [{ path: 'old.md', bytes: 1, truncated: false }], skipped: [] }),
      envelope(6, { type: 'tool_call', toolCallId: 'tool-1', name: 'mcp_a', arguments: {} }),
      envelope(7, { type: 'tool_result', toolCallId: 'tool-1', name: 'mcp_a', content: 'ok', isError: false }),
      envelope(8, { type: 'assistant_message', messageId: 'a1', text: 'One' }),
      envelope(9, { type: 'turn_ended', status: 'completed' }),
    ];
    const earlier = [older[2]];
    const newest = [
      envelope(10, { type: 'turn_started', messageId: 'u2', content: 'Second' }),
      envelope(11, { type: 'goal_updated', goalId: 'g', status: 'active', turnsUsed: 1 }),
      envelope(12, { type: 'prompt_context', rules: [{ path: 'new.md', bytes: 1, truncated: false }], skipped: [] }),
      envelope(13, { type: 'plan_updated', steps: [{ step: 'new', status: 'pending' }] }),
    ];
    const live = [
      envelope(14, { type: 'tool_call', toolCallId: 'tool-2', name: 'mcp_a', arguments: {} }),
      envelope(15, { type: 'text_delta', messageId: 'a2', text: 'Stream' }),
    ];
    act(() => { result.current.loadMessages(projectNativeHistory([...earlier, ...newest])); });
    act(() => { live.forEach(frame => emit(MessageType.ENGINE_EVENT, { ...frame })); raf.flushRAF(); });
    const sent = result.current.addUserMessage('Queued');
    // The tool of this turn shows its plain name until the snapshot's page arrives.
    expect(result.current.messages.find(message => message.uuid === 'native-tool:tool-2')?.nativeTool?.name).toBe('mcp_a');

    act(() => { result.current.prependNativeEvents('native-session', older); });
    const rows = result.current.messages;
    const uuids = rows.map(row => row.uuid);
    expect(new Set(uuids).size).toBe(uuids.length);
    // Every record once, in journal order, and the rows of the whole journal in the order it makes them.
    const journal = [...older, ...newest, ...live];
    expect(rows.flatMap(row => row.nativeEvents ?? [])).toEqual(journal);
    const whole = projectNativeHistory(journal);
    expect(rows.slice(0, whole.length)).toEqual(whole);
    expect(uuids.indexOf('u1')).toBeLessThan(uuids.indexOf('a1'));
    expect(uuids.indexOf('a1')).toBeLessThan(uuids.indexOf('u2'));
    expect(uuids.indexOf('u2')).toBeLessThan(uuids.indexOf('a2'));
    // One goal and plan row with the newest of each, no rules row, and the running reply still streams.
    expect(rows.find(row => row.uuid === 'native-goal')?.nativeGoal).toMatchObject({ goalId: 'g', turnsUsed: 1 });
    expect(rows.find(row => row.uuid === 'native-plan')?.nativePlan?.steps[0].step).toBe('new');
    expect(rows.some(row => row.uuid === 'native-rules')).toBe(false);
    expect(rows.find(row => row.uuid === 'a2')).toMatchObject({ isStreaming: true });
    expect(rows.find(row => row.uuid === 'native-tool:tool-2')?.nativeTool).toMatchObject({ name: 'Server · a', status: 'running' });
    // A row no record made stays at the end, and the turn goes on from the merged rows.
    expect(rows[rows.length - 1].uuid).toBe(sent);
    act(() => { emit(MessageType.ENGINE_EVENT, { ...envelope(16, { type: 'text_delta', messageId: 'a2', text: 'ing' }) }); raf.flushRAF(); });
    expect(result.current.messages.find(message => message.uuid === 'a2')?.message?.content).toBe('Streaming');
    // The Ledger view's margin: a row is numbered by the first record that made it, as the journal on disk gives it.
    expect(result.current.messages.find(message => message.uuid === 'a2')?.nativeSeq).toBe(15);
    expect(result.current.messages.find(message => message.uuid === 'native-tool:tool-1')?.nativeSeq).toBe(6);
    // The second piece of the reply joins the first, under the newer seq.
    expect(result.current.messages.flatMap(row => row.nativeEvents ?? []).map(frame => frame.seq))
      .toEqual([...Array.from({ length: 14 }, (_, i) => i + 1), 16]);

    // A page that arrives twice changes nothing.
    const before = result.current.messages;
    act(() => { result.current.prependNativeEvents('native-session', older); });
    expect(result.current.messages).toEqual(before);
  });

  it('takes the pieces of a reply once per frame, and any other record takes along what waits', () => {
    raf.reset();
    const { bridge, emit } = createMockBridge();
    const { result } = renderHook(() => useChatStream({ bridge, sessionId: 'native-session' }));
    act(() => emit(MessageType.ENGINE_EVENT, { ...envelope(1, { type: 'turn_started', messageId: 'u', content: 'Go' }) }));
    const started = result.current.messages;
    act(() => {
      emit(MessageType.ENGINE_EVENT, { ...envelope(2, { type: 'text_delta', messageId: 'a', text: 'One ' }) });
      emit(MessageType.ENGINE_EVENT, { ...envelope(3, { type: 'text_delta', messageId: 'a', text: 'two ' }) });
    });
    expect(result.current.messages).toBe(started);
    expect(raf.pendingFrames()).toBe(1);
    act(() => raf.flushRAF());
    expect(result.current.messages.find(message => message.uuid === 'a')?.message?.content).toBe('One two ');
    act(() => {
      emit(MessageType.ENGINE_EVENT, { ...envelope(4, { type: 'text_delta', messageId: 'a', text: 'three' }) });
      emit(MessageType.ENGINE_EVENT, { ...envelope(5, { type: 'tool_call', toolCallId: 'c', name: 'read_file', arguments: {} }) });
    });
    expect(raf.pendingFrames()).toBe(0);
    const uuids = result.current.messages.map(message => message.uuid);
    expect(result.current.messages.find(message => message.uuid === 'a')?.message?.content).toBe('One two three');
    expect(uuids.indexOf('a')).toBeLessThan(uuids.indexOf('native-tool:c'));
    expect(result.current.messages.flatMap(row => row.nativeEvents ?? []).map(frame => frame.seq)).toEqual([1, 4, 5]);

    // A chat that is cleared or switched forgets what still waited for its frame.
    act(() => emit(MessageType.ENGINE_EVENT, { ...envelope(6, { type: 'text_delta', messageId: 'a', text: ' four' }) }));
    act(() => { result.current.resetStreamState(); raf.flushRAF(); });
    expect(result.current.messages.find(message => message.uuid === 'a')?.message?.content).toBe('One two three');
  });

  it('ignores another session and duplicate text frames; cancellation settles streaming', () => {
    const { bridge, emit } = createMockBridge();
    const { result } = renderHook(() => useChatStream({ bridge, sessionId: 'native-session' }));
    act(() => emit(MessageType.ENGINE_EVENT, { ...envelope(1, { type: 'turn_started', messageId: 'u', content: 'hello' }), sessionId: 'another-session' }));
    expect(result.current.messages).toEqual([]);
    const delta = envelope(2, { type: 'text_delta', messageId: 'a', text: 'hello' });
    act(() => {
      emit(MessageType.ENGINE_EVENT, { ...envelope(1, { type: 'turn_started', messageId: 'u', content: 'hello' }) });
      emit(MessageType.ENGINE_EVENT, { ...delta }); emit(MessageType.ENGINE_EVENT, { ...delta });
      emit(MessageType.ENGINE_EVENT, { ...envelope(3, { type: 'turn_ended', status: 'cancelled' }) });
    });
    expect(result.current.messages.find(message => message.uuid === 'a')?.message?.content).toBe('hello');
    expect(result.current.isStreaming).toBe(false);
  });

  it('shows a failed turn once, as its transcript row instead of a second error banner', () => {
    const { bridge, emit } = createMockBridge();
    const errored = vi.fn();
    const { result } = renderHook(() => useChatStream({ bridge, sessionId: 'native-session', onError: errored }));
    act(() => {
      emit(MessageType.ENGINE_EVENT, { ...envelope(1, { type: 'error', message: 'Provider repeated a tool call ID; execution stopped.' }) });
      emit(MessageType.ENGINE_EVENT, { ...envelope(2, { type: 'turn_ended', status: 'failed' }) });
    });
    const rows = result.current.messages.filter(row => row.uuid?.startsWith('native-error:'));
    expect(rows).toHaveLength(1);
    expect(rows[0]?.message?.content).toBe('Provider repeated a tool call ID; execution stopped.');
    // That row carries the "Switch model…" action; the stream error banner would repeat the sentence.
    expect(result.current.error).toBeNull();
    // The session still hears about the failure.
    expect(errored).toHaveBeenCalledTimes(1);
  });

  it('keeps session runtime, selects the built-in engine, and gates unimplemented capabilities', () => {
    expect(resolveChatHarness(null, 'native')).toBe('native');
    expect(resolveChatHarness({ harness: 'native' }, 'claude')).toBe('native');
    expect(resolveChatHarness({}, 'native')).toBe('claude');
    expect(isAcpHarness('native')).toBe(false);
    expect(isAcpHarness('opencode')).toBe(true);
    expect(isAcpHarness('deepseek')).toBe(true);
    expect(NATIVE_CAPABILITIES.rewind).toBe(true);
    expect(NATIVE_CAPABILITIES.fork).toBe(true);
    expect(NATIVE_CAPABILITIES.compaction).toBe(true);
    expect(NATIVE_CAPABILITIES.mcp).toBe(true);
    expect(NATIVE_CAPABILITIES.delegation).toBe(true);
    // A native chat now switches its own profile and model; images stay opt-in per profile.
    expect(NATIVE_CAPABILITIES.modelSwitch).toBe(true);
    expect(engineCapabilitiesFor('native', { delegation: false }).delegation).toBe(false);
    expect(NATIVE_CAPABILITIES.attachments).toBe(false);
    expect(engineCapabilitiesFor('native', { read: false, attachments: true })).toMatchObject({ read: false, attachments: true, modelSwitch: true });
    // REWIND_CODE and FORK_SESSION refuse an ACP conversation, so neither is offered there, whatever is advertised.
    for (const runtime of ['opencode', 'deepseek']) {
      expect(engineCapabilitiesFor(runtime)).toMatchObject({ rewind: false, fork: false, read: true });
      expect(engineCapabilitiesFor(runtime, { rewind: true, fork: true })).toMatchObject({ rewind: false, fork: false });
    }
    expect(engineCapabilitiesFor('claude')).toMatchObject({ rewind: true, fork: true });
  });
  it('keeps history and original records while showing a durable restore notice after reload', () => {
    const events = [envelope(1, { type: 'turn_started', messageId: 'u', content: 'Change files' }),
      envelope(2, { type: 'assistant_message', messageId: 'a', text: 'Files changed' }),
      envelope(3, { type: 'checkpoint_recorded', checkpointId: 'run-1', mutationId: 'mutation', toolCallId: 'tool' }),
      envelope(4, { type: 'checkpoint_restore_finished', checkpointId: 'run-1', restoreId: 'restore', status: 'completed', files: [{ path: 'a.txt', status: 'restored' }], message: 'Workspace restored: a.txt. Inspect files before acting.' })];
    const rows = projectNativeHistory(events);
    expect(rows.find(row => row.uuid === 'u')?.message?.content).toBe('Change files');
    expect(rows.find(row => row.uuid === 'a')?.message?.content).toBe('Files changed');
    expect(rows.find(row => row.uuid === 'native-restore:restore')?.message?.content).toContain('Inspect files before acting');
    expect(rows.flatMap(row => row.nativeEvents ?? [])).toEqual(events);
    expect(projectNativeHistory([...events, events[3]])).toEqual(rows);
  });
  it('accepts a new session sequence from one and continues the original after switching back', () => {
    const { bridge, emit } = createMockBridge();
    const { result, rerender } = renderHook(({ sessionId }) => useChatStream({ bridge, sessionId }), {
      initialProps: { sessionId: 'native-session' },
    });
    act(() => emit(MessageType.ENGINE_EVENT, { ...envelope(10, { type: 'assistant_message', messageId: 'a', text: 'First session' }) }));
    act(() => { result.current.clearMessages(); });
    rerender({ sessionId: 'second-session' });
    act(() => emit(MessageType.ENGINE_EVENT, { ...envelope(1, { type: 'assistant_message', messageId: 'b', text: 'Second session' }), sessionId: 'second-session' }));
    expect(result.current.messages.find(message => message.uuid === 'b')?.message?.content).toBe('Second session');
    act(() => result.current.loadMessages(projectNativeHistory([envelope(10, { type: 'assistant_message', messageId: 'a', text: 'First session' })])));
    rerender({ sessionId: 'native-session' });
    act(() => emit(MessageType.ENGINE_EVENT, { ...envelope(11, { type: 'assistant_message', messageId: 'c', text: 'Continued after reload' }) }));
    expect(result.current.messages.find(message => message.uuid === 'a')?.message?.content).toBe('First session');
    expect(result.current.messages.find(message => message.uuid === 'c')?.message?.content).toBe('Continued after reload');
  });
  // E5: "New chat" on an offer opened an empty chat while the old one still ran; its last records came along.
  it('keeps the records of the chat it left out of a new empty chat', () => {
    const { bridge, emit } = createMockBridge();
    const { result, rerender } = renderHook(({ sessionId }) => useChatStream({ bridge, sessionId }), {
      initialProps: { sessionId: 'native-session' as string | null },
    });
    act(() => emit(MessageType.ENGINE_EVENT, { ...envelope(1, { type: 'turn_started', messageId: 'u', content: 'Old work' }) }));
    act(() => { result.current.clearMessages(); });
    rerender({ sessionId: null });
    act(() => emit(MessageType.ENGINE_EVENT, { ...envelope(2, { type: 'assistant_message', messageId: 'late', text: 'Old reply' }) }));
    expect(result.current.messages).toEqual([]);
    act(() => emit(MessageType.ENGINE_EVENT, { ...envelope(1, { type: 'turn_started', messageId: 'n', content: 'New work' }), sessionId: 'new-session' }));
    expect(result.current.messages.find(message => message.uuid === 'n')?.message?.content).toBe('New work');
  });

  // The window keeps one subscription, and it can be a chat left two navigations ago: an empty chat
  // that reserves the id of the chat it starts takes that chat's records and no other's.
  it('gives an empty chat only the records of the chat it is starting', () => {
    const { bridge, emit } = createMockBridge();
    let starting: string | null = null;
    const startingSessionId = () => starting;
    const { result, rerender } = renderHook(({ sessionId }) => useChatStream({ bridge, sessionId, startingSessionId }), {
      initialProps: { sessionId: 'native-session' as string | null },
    });
    act(() => { result.current.clearMessages(); });
    rerender({ sessionId: 'second-session' });
    rerender({ sessionId: null });
    // The chat the window left before the last one still runs and starts a turn.
    act(() => emit(MessageType.ENGINE_EVENT, { ...envelope(1, { type: 'turn_started', messageId: 'u', content: 'Old work' }) }));
    act(() => emit(MessageType.ENGINE_EVENT, { ...envelope(2, { type: 'assistant_message', messageId: 'late', text: 'Old reply' }) }));
    expect(result.current.messages).toEqual([]);
    expect(result.current.isStreaming).toBe(false);
    // The first send reserves an id; that chat's records are this chat's.
    starting = 'new-session';
    act(() => emit(MessageType.ENGINE_EVENT, { ...envelope(1, { type: 'turn_started', messageId: 'n', content: 'New work' }), sessionId: 'new-session' }));
    expect(result.current.messages.find(message => message.uuid === 'n')?.message?.content).toBe('New work');
    expect(result.current.isStreaming).toBe(true);
    act(() => emit(MessageType.ENGINE_EVENT, { ...envelope(3, { type: 'assistant_message', messageId: 'later', text: 'Old reply again' }) }));
    expect(result.current.messages.some(message => message.uuid === 'later')).toBe(false);
  });

  it('moves a queued native prompt into the transcript when its turn starts', () => {
    const { bridge, emit } = createMockBridge();
    const { result } = renderHook(() => useChatStream({ bridge }));
    let userId: string | undefined;
    act(() => { userId = result.current.addUserMessage('Queued prompt', undefined, undefined, true); });
    expect(result.current.messages[0].deliveryState).toBe('queued');
    act(() => emit(MessageType.ENGINE_EVENT, { ...envelope(1, { type: 'turn_started', messageId: userId!, content: 'Queued prompt' }) }));
    expect(result.current.messages.find(message => message.uuid === userId)?.deliveryState).toBeUndefined();
  });
  it('keeps summary frames and usage in the journal and projects one separate notice across replay', () => {
    const { bridge, emit } = createMockBridge();
    const ended = vi.fn();
    const { result } = renderHook(() => useChatStream({ bridge, sessionId: 'native-session', onStreamEnd: ended }));
    const events: EngineEventEnvelope[] = [
      envelope(1, { type: 'turn_started', messageId: 'u', content: 'Original goal' }),
      envelope(2, { type: 'assistant_message', messageId: 'a', text: 'Original answer' }),
      envelope(3, { type: 'turn_ended', status: 'completed' }),
      envelope(4, { type: 'compaction_started', compactionId: 'compact', sourceHeadSeq: 3, coveredThroughSeq: 3, beforeContextJsonBytes: 9000 }),
      envelope(5, { type: 'provider_request', requestId: 'summary-request', purpose: 'compaction', model: 'custom', messageCount: 2, contextJsonBytes: 9500 }),
      { ...envelope(6, { type: 'provider_frame', requestId: 'summary-request', purpose: 'compaction' }), provider: { protocol: 'openai_chat_completions', raw: {
        choices: [{ delta: { content: 'Summary text is private until committed' } }], unknown_future: { retained: true } } } },
      envelope(7, { type: 'usage', requestId: 'summary-request', purpose: 'compaction', usage: { prompt_tokens: 200, completion_tokens: 15, future_usage: [1, 2] } }),
      envelope(8, { type: 'compaction_committed', compactionId: 'compact', sourceHeadSeq: 3, coveredThroughSeq: 3,
        previousCompactionId: null, sourceContextSha256: 'hash', summary: 'Historical goal and decision.', beforeContextJsonBytes: 9000,
        afterContextJsonBytes: 3000, compactedTurnCount: 3, retainedTurnCount: 2 }),
    ];
    act(() => events.forEach(frame => emit(MessageType.ENGINE_EVENT, { ...frame })));
    const rows = result.current.messages;
    expect(rows.filter(row => row.type === 'assistant')).toHaveLength(1);
    expect(rows.filter(row => row.type === 'user')).toHaveLength(1);
    expect(rows.find(row => row.uuid === 'u')?.message?.content).toBe('Original goal');
    expect(rows.find(row => row.uuid === 'a')?.message?.content).toBe('Original answer');
    expect(rows.find(row => row.uuid === 'native-compaction:compact')).toMatchObject({ type: 'system', nativeCompaction: events[7].event });
    expect(rows.find(row => row.uuid === 'native-compaction:compact')?.message).toBeUndefined();
    // The running chat keeps the frame without the provider's original; the replay has every record whole.
    expect(rows.flatMap(row => row.nativeEvents ?? [])).toEqual(events.map(frame => frame.seq === 6 ? { ...frame, provider: undefined } : frame));
    const replay = projectNativeHistory([...events, events[7]]);
    expect(replay.flatMap(row => row.nativeEvents ?? [])).toEqual(events);
    expect(withoutJournal(replay)).toEqual(withoutJournal(rows));
    expect(ended).toHaveBeenCalledTimes(1);
    expect(result.current.isStreaming).toBe(false);
  });
});
