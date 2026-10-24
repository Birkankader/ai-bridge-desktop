import { ContentBlockType, type TextBlockDto } from '@/dto/message/ContentBlockDto';
import { LoadedMessageType, MessageRole } from '@/dto/common';
import type { LoadedMessageDto } from '@/types';

export const LIVE_MESSAGE_ID = 'replay-live';

/** Tool-rich history with a live assistant before its already-received result. */
export function streamingReplayFixture(entryCount: number): LoadedMessageDto[] {
  const messages: LoadedMessageDto[] = [];
  for (let i = 0; i < entryCount - 3; i++) {
    const turn = Math.floor(i / 4);
    const common = { uuid: `history-${i}`, timestamp: '2026-10-23T09:00:00.000Z' };
    if (i % 4 === 0) {
      messages.push({ ...common, type: LoadedMessageType.User, message: { role: MessageRole.User, content: `Inspect module ${turn}.` } } as LoadedMessageDto);
    } else if (i % 4 === 1) {
      messages.push({ ...common, type: LoadedMessageType.Assistant, message: { role: MessageRole.Assistant, content: [
        { type: ContentBlockType.ToolUse, id: `tool-${turn}`, name: 'Read', input: { file_path: `/project/module-${turn}.ts` } },
      ] } } as LoadedMessageDto);
    } else if (i % 4 === 2) {
      messages.push({ ...common, type: LoadedMessageType.User, message: { role: MessageRole.User, content: [
        { type: ContentBlockType.ToolResult, tool_use_id: `tool-${turn}`, content: 'export const result = "fixture output";\n'.repeat(8) },
      ] } } as LoadedMessageDto);
    } else {
      messages.push({ ...common, type: LoadedMessageType.Assistant, message: { role: MessageRole.Assistant, content: [
        { type: ContentBlockType.Text, text: `Module ${turn} inspected. ` + 'Existing completed reply. '.repeat(6) },
      ] } } as LoadedMessageDto);
    }
  }
  messages.push(
    { uuid: 'replay-prompt', type: LoadedMessageType.User, message: { role: MessageRole.User, content: 'Summarize the latest result.' } } as LoadedMessageDto,
    { uuid: LIVE_MESSAGE_ID, type: LoadedMessageType.Assistant, isStreaming: true, message: { role: MessageRole.Assistant, content: [
      { type: ContentBlockType.ToolUse, id: 'live-tool', name: 'Bash', input: { command: 'git diff --stat' } },
      { type: ContentBlockType.Text, text: 'The result is ' },
    ] } } as LoadedMessageDto,
    { uuid: 'replay-result', type: LoadedMessageType.User, message: { role: MessageRole.User, content: [
      { type: ContentBlockType.ToolResult, tool_use_id: 'live-tool', content: '3 files changed' },
    ] } } as LoadedMessageDto,
  );
  return messages;
}

/** Mirrors useChatStream's immutable array update, excluding React and RAF. */
export function replayTextDelta(messages: LoadedMessageDto[], delta = 'one more token '): LoadedMessageDto[] {
  return messages.map(message => {
    if (message.uuid !== LIVE_MESSAGE_ID) return message;
    const content = [...message.message!.content as TextBlockDto[]];
    const last = content[content.length - 1];
    content[content.length - 1] = { ...last, text: last.text + delta };
    return { ...message, message: { ...message.message!, content } };
  });
}

/** Instrument separately from timing so getters do not skew the benchmark. */
export function countHistoricalReads(messages: LoadedMessageDto[]) {
  const reads = { type: 0, content: 0 };
  for (const message of messages.slice(0, -3)) {
    const type = message.type;
    Object.defineProperty(message, 'type', { enumerable: true, configurable: true, get: () => { reads.type++; return type; } });
    if (message.message) {
      const content = message.message.content;
      Object.defineProperty(message.message, 'content', { enumerable: true, configurable: true, get: () => { reads.content++; return content; } });
    }
  }
  return reads;
}
