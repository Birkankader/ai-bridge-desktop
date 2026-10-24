import { ContentBlockType } from '@/dto/message/ContentBlockDto';
import type { AnyContentBlockDto, ThinkingBlockDto, ToolUseBlockDto } from '@/dto/message/ContentBlockDto';
import type { LoadedMessageDto } from '@/types';

/**
 * `msg` with its latest thinking block that has no duration yet given
 * `durationMillis`, or `msg` itself when every thinking block has one.
 */
export function stampThinkingDuration(msg: LoadedMessageDto, durationMillis: number): LoadedMessageDto {
  const blocks = Array.isArray(msg.message?.content) ? [...msg.message!.content] : [];
  for (let i = blocks.length - 1; i >= 0; i--) {
    const block = blocks[i];
    if (block.type === ContentBlockType.Thinking && (block as ThinkingBlockDto).durationMillis === undefined) {
      blocks[i] = { ...(block as ThinkingBlockDto), durationMillis };
      return { ...msg, message: { ...msg.message!, content: blocks } };
    }
  }
  return msg;
}

/**
 * A streaming entry's content once the CLI's final payload for the current turn
 * arrives: blocks from previous turns (before `turnStart`) are preserved, and the
 * current turn's streamed blocks are replaced with the final ones.
 */
export function mergeFinalTurnBlocks(
  existingBlocks: AnyContentBlockDto[],
  turnStart: number,
  finalTurnBlocks: AnyContentBlockDto[],
): AnyContentBlockDto[] {
  // Preserve blocks from previous turns, replace current turn's blocks
  const preservedBlocks = existingBlocks.slice(0, turnStart);
  // A tool_use in the final payload can carry an empty `input` while the
  // streamed input_json deltas already assembled the real arguments —
  // the CLI emits this event mid-turn, before the tool call is complete.
  // Replacing blindly would blank the tool card (issue #232), so keep
  // whichever side actually has arguments.
  return [...preservedBlocks, ...finalTurnBlocks.map(block => {
    if (block.type !== ContentBlockType.ToolUse) return block;
    const incoming = block as ToolUseBlockDto;
    if (incoming.input && Object.keys(incoming.input).length > 0) return block;
    const streamed = existingBlocks.find(
      b => b.type === ContentBlockType.ToolUse && (b as ToolUseBlockDto).id === incoming.id,
    ) as ToolUseBlockDto | undefined;
    if (!streamed?.input || Object.keys(streamed.input).length === 0) return block;
    return { ...incoming, input: streamed.input };
  })];
}
