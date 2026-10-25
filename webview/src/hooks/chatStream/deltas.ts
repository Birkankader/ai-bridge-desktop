import { ContentBlockType } from '@/dto/message/ContentBlockDto';
import type { AnyContentBlockDto, TextBlockDto, ThinkingBlockDto, ToolUseBlockDto } from '@/dto/message/ContentBlockDto';
import { parsePartialJson } from '@/utils/parsePartialJson';
import type { ChatStreamRuntime } from './runtime';

/**
 * RAF flush - batch update for delta accumulation.
 *
 * Rule for every setMessages updater in chatStream: React runs an updater when
 * it renders, which can be after the calling handler (and the next ones) have
 * moved on, and runs it twice under StrictMode. So an updater must not do what
 * is wrong to delay or to repeat: call a callback, append to or clear a buffer
 * ref, read the clock. That work happens before the setMessages call, and the
 * updater uses its result. Block-index refs are the one exception: an updater
 * may set one to a value that follows from `prev` (a second run sets the same
 * value), and later updaters of the same render read it.
 */
export function flushPendingDeltas(rt: ChatStreamRuntime): void {
  const {
    rafIdRef, streamingMessageIdRef, pendingTextRef, pendingThinkingRef, pendingInputJsonRef, pendingThinkingTokensRef,
    activeThinkingBlockIndexRef, activeTextBlockIndexRef, activeToolUseBlockIndexRef, pendingInputJsonToolIdRef,
    accumulatedInputJsonRef,
  } = rt.refs;
  rafIdRef.current = null;
  const msgId = streamingMessageIdRef.current;
  if (!msgId) return;

  const textDelta = pendingTextRef.current;
  const thinkingDelta = pendingThinkingRef.current;
  const inputJsonDelta = pendingInputJsonRef.current;
  const thinkingTokens = pendingThinkingTokensRef.current;
  if (!textDelta && !thinkingDelta && !inputJsonDelta && thinkingTokens === null) return;

  pendingTextRef.current = '';
  pendingThinkingRef.current = '';
  pendingInputJsonRef.current = '';
  pendingThinkingTokensRef.current = null;

  // The tool input as of this frame, advanced exactly once per flush.
  const pendingToolId = pendingInputJsonToolIdRef.current;
  let parsedToolInput: Record<string, unknown> | undefined;
  if (inputJsonDelta) {
    // accumulatedInputJsonRef holds the full JSON string across all RAF frames
    accumulatedInputJsonRef.current += inputJsonDelta;
    parsedToolInput = parsePartialJson(accumulatedInputJsonRef.current);
  }

  rt.set.setMessages(prev => prev.map(msg => {
    if (msg.uuid !== msgId) return msg;

    const currentBlocks: AnyContentBlockDto[] = Array.isArray(msg.message?.content)
      ? [...msg.message!.content]
      : [];

    // Append thinking delta to the active thinking block (index-based),
    // and fold in the latest live token estimate when present.
    if (thinkingDelta || thinkingTokens !== null) {
      const idx = activeThinkingBlockIndexRef.current;
      if (idx >= 0 && idx < currentBlocks.length && currentBlocks[idx].type === ContentBlockType.Thinking) {
        const block = currentBlocks[idx] as ThinkingBlockDto;
        currentBlocks[idx] = {
          ...block,
          thinking: thinkingDelta ? block.thinking + thinkingDelta : block.thinking,
          ...(thinkingTokens !== null ? { estimatedTokens: thinkingTokens } : {}),
        };
      } else if (thinkingDelta) {
        // Fallback: no active thinking block yet, create one
        currentBlocks.push({
          type: ContentBlockType.Thinking,
          thinking: thinkingDelta,
          ...(thinkingTokens !== null ? { estimatedTokens: thinkingTokens } : {}),
        } as ThinkingBlockDto);
        activeThinkingBlockIndexRef.current = currentBlocks.length - 1;
      }
    }

    // Append text delta to the active text block (index-based)
    if (textDelta) {
      const idx = activeTextBlockIndexRef.current;
      if (idx >= 0 && idx < currentBlocks.length && currentBlocks[idx].type === ContentBlockType.Text) {
        const block = currentBlocks[idx] as TextBlockDto;
        currentBlocks[idx] = { ...block, text: block.text + textDelta };
      } else {
        // Fallback: no active text block yet, create one
        currentBlocks.push({ type: ContentBlockType.Text, text: textDelta } as TextBlockDto);
        activeTextBlockIndexRef.current = currentBlocks.length - 1;
      }
    }

    // Append input JSON delta to the active tool_use block
    // Resolve the target by the id of the tool_use whose input is streaming,
    // captured at the call, and only fall back to the active index when no id
    // is known. Resolving by index alone dropped the delta whenever the
    // `assistant` event reset the index before this frame ran: the first frame
    // of a tool (issue #232), and every later one while the id was cleared
    // after each frame, which kept the tool card at the previous frame's input.
    if (inputJsonDelta) {
      let idx = pendingToolId
        ? currentBlocks.findIndex(
            b => b.type === ContentBlockType.ToolUse && (b as ToolUseBlockDto).id === pendingToolId,
          )
        : -1;
      if (idx < 0) idx = activeToolUseBlockIndexRef.current;

      if (idx >= 0 && idx < currentBlocks.length && currentBlocks[idx].type === ContentBlockType.ToolUse) {
        const block = currentBlocks[idx] as ToolUseBlockDto;
        currentBlocks[idx] = { ...block, input: parsedToolInput ?? block.input };
      }
    }

    return { ...msg, message: { ...msg.message!, content: currentBlocks } };
  }));
}

/** Schedule RAF flush */
export function scheduleFlush(rt: ChatStreamRuntime): void {
  const { rafIdRef } = rt.refs;
  if (!rafIdRef.current) {
    rafIdRef.current = requestAnimationFrame(() => flushPendingDeltas(rt));
  }
}
