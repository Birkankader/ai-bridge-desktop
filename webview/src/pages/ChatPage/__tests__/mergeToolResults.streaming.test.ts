import { describe, expect, it } from 'vitest';
import { ContentBlockType, type AnyContentBlockDto, type ToolUseBlockDto } from '@/dto/message/ContentBlockDto';
import { LoadedMessageType, MessageRole } from '@/dto/common';
import type { LoadedMessageDto } from '@/types';
import { createToolResultMerger, mergeToolResults } from '../mergeToolResults';
import { countHistoricalReads, LIVE_MESSAGE_ID, replayTextDelta, streamingReplayFixture } from '../performance/__tests__/streamingReplayFixture';

const live = (messages: LoadedMessageDto[]) => messages.find(message => message.uuid === LIVE_MESSAGE_ID)!;
const blocks = (message: LoadedMessageDto) => message.message!.content as AnyContentBlockDto[];
const tool = (message: LoadedMessageDto) => blocks(message).find(block => block.type === ContentBlockType.ToolUse) as ToolUseBlockDto;

describe('streaming assistant merge projection', () => {
  it.each([100, 1000, 10000])('replays %i source entries without inspecting historical content again', entryCount => {
    let messages = streamingReplayFixture(entryCount);
    const reads = countHistoricalReads(messages);
    const merge = createToolResultMerger();
    const initial = merge(messages);
    const initialText = JSON.stringify(live(initial));
    reads.type = 0;
    reads.content = 0;
    let rendered = initial;
    for (let frame = 0; frame < 8; frame++) {
      messages = replayTextDelta(messages);
      const next = merge(messages);
      expect(next).not.toBe(rendered);
      // The assistant is before its raw tool result, and merged output indices
      // differ from source indices. Both attachment and position must survive.
      expect(tool(live(next))).toBe(tool(live(initial)));
      expect(next.slice(0, -1).every((message, index) => message === initial[index])).toBe(true);
      rendered = next;
    }
    // Work assertions are deterministic; wall-clock measurements live in the
    // opt-in replay benchmark rather than acting as machine-sensitive gates.
    expect({ ...reads }).toEqual({ type: 0, content: 0 });
    expect(rendered).toEqual(mergeToolResults(messages));
    expect(JSON.stringify(live(initial))).toBe(initialText);
    expect(tool(live(messages)).tool_result).toBeUndefined();
  });

  it('preserves every changed assistant field and leaves frozen source entries untouched', () => {
    const messages = streamingReplayFixture(12);
    for (const message of messages) {
      if (Array.isArray(message.message?.content)) {
        message.message.content.forEach(Object.freeze);
        Object.freeze(message.message.content);
      }
      Object.freeze(message.message);
      Object.freeze(message);
    }
    Object.freeze(messages);
    const merge = createToolResultMerger();
    const initial = merge(messages);
    const next = replayTextDelta(messages).map(message => message.uuid === LIVE_MESSAGE_ID
      ? { ...message, isStreaming: false, timestamp: '2026-10-23T10:00:00.000Z', futureCliField: { original: true },
        message: { ...message.message!, futureMessageField: { original: 'nested metadata' } },
      } as LoadedMessageDto
      : message);

    const rendered = merge(next);

    expect(rendered).toEqual(mergeToolResults(next));
    expect(live(rendered)).toMatchObject({ isStreaming: false, timestamp: '2026-10-23T10:00:00.000Z', futureCliField: { original: true },
      message: { futureMessageField: { original: 'nested metadata' } },
    });
    expect(tool(live(rendered))).toBe(tool(live(initial)));
    expect(tool(live(messages)).tool_result).toBeUndefined();
  });

  it('detects replacing an entry in the same input array', () => {
    const messages = streamingReplayFixture(12);
    const merge = createToolResultMerger();
    const initial = merge(messages);
    const changed = replayTextDelta(messages);
    const index = messages.findIndex(message => message.uuid === LIVE_MESSAGE_ID);
    messages[index] = changed[index];

    const rendered = merge(messages);

    expect(rendered).toEqual(mergeToolResults(messages));
    expect(live(rendered)).not.toBe(live(initial));
  });

  it.each(['sourceToolUseID', 'parentToolUseID'] as const)(
    'uses the full attachment pass for a single linked assistant delta (%s)', link => {
      const merge = createToolResultMerger();
      const messages = streamingReplayFixture(12).map(message => message.uuid === LIVE_MESSAGE_ID
        ? { ...message, [link]: 'tool-0' } : message);
      const reads = countHistoricalReads(messages);
      merge(messages);
      reads.content = 0;
      const updated = replayTextDelta(messages);
      const rendered = merge(updated);

      expect(reads.content).toBeGreaterThan(0);
      expect(rendered).toEqual(mergeToolResults(updated));
      expect(live(rendered)).toHaveProperty(link, 'tool-0');
    },
  );

  it.each(['uuid', 'sourceToolUseID', 'parentToolUseID'] as const)(
    'rebuilds when assistant %s metadata changes or is removed', field => {
      const merge = createToolResultMerger();
      let messages = streamingReplayFixture(12);
      merge(messages);
      messages = replayTextDelta(messages);
      merge(messages);
      const index = messages.findIndex(message => message.uuid === LIVE_MESSAGE_ID);
      messages = messages.map((message, messageIndex) => messageIndex === index
        ? { ...message, [field]: field === 'uuid' ? 'replacement-assistant' : 'tool-0' } : message);
      expect(merge(messages)).toEqual(mergeToolResults(messages));

      messages = messages.map((message, messageIndex) => {
        if (messageIndex !== index) return message;
        const changed = { ...message };
        delete changed[field];
        return changed;
      });
      expect(merge(messages)).toEqual(mergeToolResults(messages));
    },
  );

  it.each(['result', 'tool input', 'tool removal', 'prepend', 'two assistants'] as const)(
    'rebuilds attachments after %s changes following a cached delta', change => {
      const merge = createToolResultMerger();
      let messages = streamingReplayFixture(20);
      merge(messages);
      messages = replayTextDelta(messages);
      merge(messages);

      if (change === 'result') {
        messages = messages.map(message => message.uuid === 'replay-result'
          ? { ...message, message: { ...message.message!, content: [{ type: ContentBlockType.ToolResult, tool_use_id: 'live-tool', content: 'updated result' }] } } as LoadedMessageDto
          : message);
      } else if (change === 'tool input' || change === 'tool removal') {
        messages = messages.map(message => message.uuid === LIVE_MESSAGE_ID
          ? { ...message, message: { ...message.message!, content: change === 'tool removal'
            ? blocks(message).filter(block => block.type !== ContentBlockType.ToolUse)
            : blocks(message).map(block => block.type === ContentBlockType.ToolUse ? { ...block, input: { command: 'pwd' } } : block),
          } } : message);
      } else if (change === 'prepend') {
        messages = [{ uuid: 'older', type: LoadedMessageType.User, message: { role: MessageRole.User, content: 'Older prompt' } } as LoadedMessageDto, ...messages];
      } else {
        messages = replayTextDelta(messages).map((message, index) => index === 1
          ? { ...message, timestamp: '2026-10-23T08:00:00.000Z' } : message);
      }

      const rendered = merge(messages);
      expect(rendered).toEqual(mergeToolResults(messages));
      if (change === 'tool removal') expect(rendered.some(message => message.uuid === 'replay-result')).toBe(true);
      const continued = replayTextDelta(messages);
      expect(merge(continued)).toEqual(mergeToolResults(continued));
    },
  );

  it('refreshes task progress and child messages after cached text updates', () => {
    const merge = createToolResultMerger();
    let messages = streamingReplayFixture(12);
    const progress = (text: string) => ({
      uuid: 'progress', type: LoadedMessageType.Progress, parentToolUseID: 'live-tool',
      data: { type: 'agent_progress', message: { message: { role: 'assistant', content: [{ type: 'text', text }] } } },
      timestamp: '2026-10-23T09:00:00.000Z',
    }) as unknown as LoadedMessageDto;
    const child = (text: string) => ({ uuid: 'child', type: LoadedMessageType.User, sourceToolUseID: 'live-tool',
      message: { role: MessageRole.User, content: text } }) as LoadedMessageDto;
    messages.push(progress('first'), child('original prompt'));
    merge(messages);
    messages = replayTextDelta(messages);
    merge(messages);
    messages = messages.map(message => message.uuid === 'progress' ? progress('finished')
      : message.uuid === 'child' ? child('updated prompt') : message);

    expect(merge(messages)).toEqual(mergeToolResults(messages));
    messages = replayTextDelta(messages);
    expect(merge(messages)).toEqual(mergeToolResults(messages));
  });

  it('clears the cached projection when a transcript is replaced', () => {
    const merge = createToolResultMerger();
    const messages = streamingReplayFixture(12);
    const initial = merge(messages);
    merge(replayTextDelta(messages));
    expect(merge([])).toEqual([]);
    const reopened = merge(messages);
    expect(reopened).toEqual(mergeToolResults(messages));
    expect(tool(live(reopened))).not.toBe(tool(live(initial)));
  });

  it('refreshes and removes workflow notifications after a cached text update', () => {
    const merge = createToolResultMerger();
    const notification = (status: string) => ({
      uuid: 'notification', type: LoadedMessageType.User,
      message: { role: MessageRole.User, content: `<task-notification><tool-use-id>live-tool</tool-use-id><status>${status}</status></task-notification>` },
    }) as LoadedMessageDto;
    let messages = [...streamingReplayFixture(12), notification('running')];
    merge(messages);
    messages = replayTextDelta(messages);
    merge(messages);
    messages = messages.map(message => message.uuid === 'notification' ? notification('completed') : message);
    expect(merge(messages)).toEqual(mergeToolResults(messages));
    messages = replayTextDelta(messages.filter(message => message.uuid !== 'notification'));
    const rendered = merge(messages);
    expect(rendered).toEqual(mergeToolResults(messages));
    expect(tool(live(rendered)).workflowNotification).toBeUndefined();
  });
});
