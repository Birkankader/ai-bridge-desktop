import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest';
import { act, renderHook } from '@testing-library/react';
import { useChatStream } from '@/hooks/useChatStream';
import { createMockBridge, installRafStub, streamEvent, type RafStub } from '@/hooks/__tests__/chatStreamHarness';
import { createToolResultMerger } from '../../mergeToolResults';
import { restoreQueuedMessages } from '../../restoreQueuedMessages';
import { groupIntoSendSections } from '../../groupIntoSendSections';
import { foldApiRetries } from '../../foldApiRetries';
import { countHistoricalReads, replayTextDelta, streamingReplayFixture } from './streamingReplayFixture';

const frames = 40;
const samples = 5;
const median = (values: number[]) => [...values].sort((a, b) => a - b)[Math.floor(values.length / 2)];
const runtimeProcess = (globalThis as typeof globalThis & { process?: {
  env: Record<string, string | undefined>;
  version: string;
  platform: string;
  arch: string;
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
