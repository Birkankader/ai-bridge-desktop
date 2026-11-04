import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest';
import { act, renderHook } from '@testing-library/react';
import { useChatStream } from '@/hooks/useChatStream';
import { createMockBridge, installRafStub, streamEvent, type RafStub } from '@/hooks/__tests__/chatStreamHarness';
import { createToolResultMerger } from '../../mergeToolResults';
import { restoreQueuedMessages } from '../../restoreQueuedMessages';
import { groupIntoSendSections } from '../../groupIntoSendSections';
import { foldApiRetries } from '../../foldApiRetries';
import { countHistoricalReads, replayTextDelta, streamingReplayFixture } from './streamingReplayFixture';
import { projectNativeHistory } from '@/hooks/chatStream/nativeProjection';
import { MessageType, type EngineEvent, type EngineEventEnvelope } from '@/shared';

const frames = 40;
const samples = 5;
const median = (values: number[]) => [...values].sort((a, b) => a - b)[Math.floor(values.length / 2)];
const runtimeProcess = (globalThis as typeof globalThis & { process?: {
  env: Record<string, string | undefined>;
  version: string;
  platform: string;
  arch: string;
  memoryUsage: () => { heapUsed: number };
} }).process;

// Opt in through the existing build command; normal CI has behavioral tests,
// not assertions whose outcome depends on CPU load or timer precision.
describe.skipIf(runtimeProcess?.env.AI_BRIDGE_STREAM_BENCHMARK !== '1')('streaming transform replay benchmark', () => {
  it.each([100, 1000, 10000])('%i source entries / 40 identical text-delta frames', entryCount => {
    const measurements: Record<string, number[]> = { update: [], restore: [], merge: [], filterAndFold: [], grouping: [], total: [] };
    let renderedCount = 0;
    let sectionCount = 0;
    for (let sample = -1; sample < samples; sample++) {
      let messages = streamingReplayFixture(entryCount);
      const merge = createToolResultMerger();
      merge(messages);
      const elapsed = { update: 0, restore: 0, merge: 0, filterAndFold: 0, grouping: 0, total: 0 };
      for (let frame = 0; frame < frames; frame++) {
        const started = performance.now();
        messages = replayTextDelta(messages);
        const updated = performance.now();
        const restored = restoreQueuedMessages(messages);
        const didRestore = performance.now();
        const merged = merge(restored);
        const didMerge = performance.now();
        const folded = foldApiRetries(merged.filter(message => message.deliveryState !== 'queued'));
        const didFold = performance.now();
        const sections = groupIntoSendSections(folded);
        const didGroup = performance.now();
        renderedCount = folded.length;
        sectionCount = sections.length;
        elapsed.update += updated - started;
        elapsed.restore += didRestore - updated;
        elapsed.merge += didMerge - didRestore;
        elapsed.filterAndFold += didFold - didMerge;
        elapsed.grouping += didGroup - didFold;
        elapsed.total += didGroup - started;
      }
      if (sample >= 0) {
        for (const stage of Object.keys(elapsed) as Array<keyof typeof elapsed>) measurements[stage].push(elapsed[stage] / frames);
      }
    }
    const instrumented = streamingReplayFixture(entryCount);
    const reads = countHistoricalReads(instrumented);
    const merge = createToolResultMerger();
    merge(instrumented);
    reads.type = 0;
    reads.content = 0;
    merge(replayTextDelta(instrumented));
    console.info('STREAM_REPLAY', JSON.stringify({
      entryCount, frames, samples, renderedCount, sectionCount,
      runtime: { node: runtimeProcess?.version, platform: runtimeProcess?.platform, arch: runtimeProcess?.arch },
      medianMsPerFrame: Object.fromEntries(Object.entries(measurements).map(([stage, values]) => [stage, Number(median(values).toFixed(4))])),
      samplesMsPerFrame: measurements,
      historicalReadsPerMerge: reads,
      scope: 'pure transforms; update mirrors useChatStream, excludes React commits/RAF/layout/paint',
    }));
    expect(renderedCount).toBeGreaterThan(0);
    expect(sectionCount).toBeGreaterThan(0);
  });
});

// The same kind of delta stream through the real hook: buffering, the RAF
// flush and React's commit of the updated list, which the transform replay
// above leaves out. M5 compares these numbers before and after splitting
// useChatStream into hooks/chatStream/.
describe.skipIf(runtimeProcess?.env.AI_BRIDGE_STREAM_BENCHMARK !== '1')('useChatStream live replay benchmark', () => {
  const hookFrames = 200;
  const hookSamples = 7;
  let raf: RafStub;
  beforeAll(() => { raf = installRafStub(); });
  afterAll(() => { vi.unstubAllGlobals(); });

  it.each([100, 1000, 10000])('%i loaded entries / 200 text-delta frames through the hook', entryCount => {
    const measurements: Record<'deltaToCommit' | 'total', number[]> = { deltaToCommit: [], total: [] };
    const log = vi.spyOn(console, 'log').mockImplementation(() => {});
    let finalLength = 0;
    try {
      for (let sample = -1; sample < hookSamples; sample++) {
        raf.reset();
        const { bridge, emit } = createMockBridge();
        const { result, unmount } = renderHook(() => useChatStream({ bridge }));
        act(() => result.current.loadMessages(streamingReplayFixture(entryCount)));
        act(() => { result.current.addUserMessage('Next question'); });
        act(() => { streamEvent(emit, { type: 'content_block_start', index: 0, content_block: { type: 'text', text: '' } }); });
        let deltaToCommit = 0;
        const started = performance.now();
        for (let frame = 0; frame < hookFrames; frame++) {
          const frameStart = performance.now();
          act(() => {
            streamEvent(emit, { type: 'content_block_delta', index: 0, delta: { type: 'text_delta', text: 'one more token ' } });
            raf.flushRAF();
          });
          deltaToCommit += performance.now() - frameStart;
        }
        const total = performance.now() - started;
        finalLength = result.current.messages.length;
        const reply = result.current.messages[result.current.messages.length - 1];
        expect((reply.message?.content as Array<{ text?: string }>)[0].text).toBe('one more token '.repeat(hookFrames));
        unmount();
        if (sample >= 0) {
          measurements.deltaToCommit.push(deltaToCommit / hookFrames);
          measurements.total.push(total / hookFrames);
        }
      }
    } finally {
      log.mockRestore();
    }
    console.info('STREAM_HOOK_REPLAY', JSON.stringify({
      entryCount, frames: hookFrames, samples: hookSamples,
      runtime: { node: runtimeProcess?.version, platform: runtimeProcess?.platform, arch: runtimeProcess?.arch },
      medianMsPerFrame: Object.fromEntries(Object.entries(measurements).map(([stage, values]) => [stage, Number(median(values).toFixed(4))])),
      samplesMsPerFrame: measurements,
      scope: 'useChatStream: CLI_EVENT delta -> RAF flush -> React commit; no DOM rendering',
    }));
    // loaded entries + the user prompt + the streaming reply
    expect(finalLength).toBe(entryCount + 2);
  });
});

const nativeProjectionFixture = (eventCount: number): EngineEventEnvelope[] => {
  const events: EngineEventEnvelope[] = [];
  let turn = 0;
  while (events.length < eventCount) {
    const push = (event: EngineEvent) => {
      if (events.length >= eventCount) return;
      events.push({ schemaVersion: 1, runtimeId: 'native', sessionId: 'native-bench',
        runId: `run-${turn}`, seq: events.length + 1, timestamp: '2026-10-30T00:00:00.000Z', event });
    };
    push({ type: 'turn_started', messageId: `u-${turn}`, content: `Question ${turn}` });
    for (let delta = 0; delta < 8; delta++) push({ type: 'text_delta', messageId: `a-${turn}`, text: 'token ' });
    push({ type: 'assistant_message', messageId: `a-${turn}`, text: 'answer' });
    push({ type: 'tool_call', toolCallId: `c-${turn}`, name: 'read_file', arguments: { path: 'src/lib.rs' } });
    push({ type: 'tool_result', toolCallId: `c-${turn}`, name: 'read_file', content: 'text', isError: false, outcome: 'completed' });
    push({ type: 'usage', usage: { prompt_tokens: 10, completion_tokens: 2 } });
    push({ type: 'turn_ended', status: 'completed' });
    turn++;
  }
  return events;
};

describe.skipIf(runtimeProcess?.env.AI_BRIDGE_STREAM_BENCHMARK !== '1')('native history projection benchmark', () => {
  it('projects 10000/20000/40000 raw events with near-linear growth', () => {
    const counts = [10000, 20000, 40000];
    const measured = counts.map(eventCount => {
      const events = nativeProjectionFixture(eventCount);
      const samples: number[] = [];
      let visible = 0;
      let heapDeltaBytes = 0;
      for (let sample = -1; sample < 5; sample++) {
        const before = runtimeProcess?.memoryUsage().heapUsed ?? 0;
        const started = performance.now();
        const rows = projectNativeHistory(events);
        const elapsed = performance.now() - started;
        const after = runtimeProcess?.memoryUsage().heapUsed ?? 0;
        visible = rows.length;
        const journalEvents = rows.flatMap(row => row.nativeEvents ?? []);
        expect(journalEvents).toHaveLength(eventCount);
        if (sample >= 0) {
          samples.push(elapsed);
          heapDeltaBytes = after - before;
        }
      }
      return { eventCount, visible, heapDeltaBytes, medianMs: Number(median(samples).toFixed(3)), samples };
    });
    console.info('NATIVE_PROJECTION', JSON.stringify({
      measured,
      ratio20kTo40k: Number((measured[2].medianMs / measured[1].medianMs).toFixed(2)),
      runtime: { node: runtimeProcess?.version, platform: runtimeProcess?.platform, arch: runtimeProcess?.arch },
      scope: 'projectNativeHistory only; excludes IPC transfer and React rendering; heap delta is Node heapUsed without a forced GC',
    }));
    expect(measured.every(row => row.visible > 0)).toBe(true);
  }, 60_000);
});

describe.skipIf(runtimeProcess?.env.AI_BRIDGE_STREAM_BENCHMARK !== '1')('native session open and live streaming benchmark', () => {
  it.each([10000, 20000, 40000])('opens %i raw events through useChatStream', eventCount => {
    const events = nativeProjectionFixture(eventCount);
    const samples: number[] = [];
    let rows = 0;
    let heapDeltaBytes = 0;
    for (let sample = -1; sample < 3; sample++) {
      const { bridge } = createMockBridge();
      const { result, unmount } = renderHook(() => useChatStream({ bridge, sessionId: 'native-bench' }));
      const before = runtimeProcess?.memoryUsage().heapUsed ?? 0;
      const started = performance.now();
      act(() => { result.current.loadMessages(projectNativeHistory(events)); });
      const elapsed = performance.now() - started;
      const after = runtimeProcess?.memoryUsage().heapUsed ?? 0;
      rows = result.current.messages.length;
      unmount();
      if (sample >= 0) {
        samples.push(elapsed);
        heapDeltaBytes = after - before;
      }
    }
    console.info('NATIVE_SESSION_OPEN', JSON.stringify({
      eventCount, rows, heapDeltaBytes, medianMs: Number(median(samples).toFixed(3)), samples,
      runtime: { node: runtimeProcess?.version, platform: runtimeProcess?.platform, arch: runtimeProcess?.arch },
      scope: 'projectNativeHistory + useChatStream loadMessages; no DOM rows; heap delta is Node heapUsed without a forced GC',
    }));
    expect(rows).toBeGreaterThan(0);
  }, 120_000);

  it('streams 200 native deltas into a 20000-event session', () => {
    // A frame runs after every ten pieces, as a window drawing at its rate would.
    const raf = installRafStub();
    const events = nativeProjectionFixture(20000);
    const { bridge, emit } = createMockBridge();
    const { result } = renderHook(() => useChatStream({ bridge, sessionId: 'native-bench' }));
    act(() => { result.current.loadMessages(projectNativeHistory(events)); });
    let seq = events.length;
    const frame = (event: EngineEvent) => {
      seq += 1;
      emit(MessageType.ENGINE_EVENT, { schemaVersion: 1, runtimeId: 'native', sessionId: 'native-bench',
        runId: 'run-stream', seq, timestamp: '2026-10-30T00:00:00.000Z', event });
    };
    const started = performance.now();
    frame({ type: 'turn_started', messageId: 'stream-user', content: 'continue' });
    for (let batch = 0; batch < 20; batch++) {
      act(() => {
        for (let delta = 0; delta < 10; delta++) frame({ type: 'text_delta', messageId: 'stream-assistant', text: 'token ' });
        raf.flushRAF();
      });
    }
    act(() => {
      frame({ type: 'assistant_message', messageId: 'stream-assistant', text: 'token '.repeat(200) });
      frame({ type: 'turn_ended', status: 'completed' });
    });
    const elapsed = performance.now() - started;
    const reply = result.current.messages.find(message => message.uuid === 'stream-assistant');
    console.info('NATIVE_LIVE_STREAM', JSON.stringify({
      historyEvents: events.length, frames: 200, totalMs: Number(elapsed.toFixed(2)), rows: result.current.messages.length,
      runtime: { node: runtimeProcess?.version, platform: runtimeProcess?.platform, arch: runtimeProcess?.arch },
      scope: 'native ENGINE_EVENT -> projectNativeEvent -> React state commit; no DOM rows',
    }));
    expect(reply?.message?.content).toBe('token '.repeat(200));
    vi.unstubAllGlobals();
  }, 120_000);
});
