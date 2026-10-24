import { ContentBlockType } from '@/dto/message/ContentBlockDto';
import type { AnyContentBlockDto, TextBlockDto, ThinkingBlockDto, ToolUseBlockDto } from '@/dto/message/ContentBlockDto';
import type { CliStreamDelta, CliStreamEvent, CliStreamInnerEvent } from '@/types/cli-events';
import { stampThinkingDuration } from '../contentBlocks';
import { flushPendingDeltas, scheduleFlush } from '../deltas';
import { ensureStreamingPlaceholder, sealStreamingAssistant } from '../resets';
import type { ChatStreamRuntime } from '../runtime';

/** ── stream_event ── (`--include-partial-messages`) */
export function handleStreamEvent(rt: ChatStreamRuntime, cliEvent: CliStreamEvent): void {
  const innerEvent = cliEvent.event;
  if (!innerEvent) return;

  const streamEventType = innerEvent.type;
  const delta = innerEvent.delta;

  // message_start: the CLI begins a NEW assistant message.
  //
  // A turn that runs tools does not stop at one message — the CLI keeps
  // going and starts another for each continuation. The placeholder,
  // though, lives until `result`, so every message resolved to the same
  // entry and each payload replaced the previous message's blocks instead
  // of following them. What that dropped was the finished message's
  // `tool_use`; its `tool_result` still arrived, found no tool call to
  // fold into, and was left as a bubble with nothing in it — one per
  // overwritten message, which is why they appeared in runs (issue #232).
  //
  // Sealing belongs here and not on the `assistant` payload: this event
  // arrives before any of the new message's deltas, so the entry closes on
  // exactly the content that belongs to it. Sealing on the payload instead
  // let the following deltas keep flowing into the entry that was just
  // closed, which both corrupted it and re-rendered the same text under
  // the next one.
  if (streamEventType === 'message_start') {
    startApiMessage(rt, innerEvent);
    // Falls through: the event carries no delta, so the handlers below are
    // no-ops for it, and returning here would be a behaviour change beyond
    // the seal.
  }

  // content_block_start: a new content block begins
  if (streamEventType === 'content_block_start') {
    startContentBlock(rt, innerEvent);
    return;
  }

  // content_block_stop: the current block ends
  if (streamEventType === 'content_block_stop') {
    stopContentBlock(rt);
    return;
  }

  // Handle content_block_delta
  if (!delta) return;
  bufferDelta(rt, delta);
}

function startApiMessage(rt: ChatStreamRuntime, innerEvent: CliStreamInnerEvent): void {
  const { streamingApiMessageIdRef } = rt.refs;
  const startedApiMessageId = innerEvent.message?.id;
  if (
    startedApiMessageId
    && streamingApiMessageIdRef.current
    && startedApiMessageId !== streamingApiMessageIdRef.current
  ) {
    sealStreamingAssistant(rt);
  }
  if (startedApiMessageId) streamingApiMessageIdRef.current = startedApiMessageId;
}

function startContentBlock(rt: ChatStreamRuntime, innerEvent: CliStreamInnerEvent): void {
  const {
    pendingInputJsonToolIdRef, activeBlockIndexRef, streamingMessageIdRef, activeTextBlockIndexRef,
    activeToolUseBlockIndexRef, accumulatedInputJsonRef, activeThinkingBlockIndexRef, thinkingStartAtRef,
  } = rt.refs;
  ensureStreamingPlaceholder(rt);

  const contentBlock = innerEvent.content_block;
  const blockIndex = innerEvent.index;
  if (!contentBlock) return;

  // Remember which tool_use the following input_json deltas belong to, so
  // a delayed flush can still find it after the index has been reset.
  if (contentBlock.type === ContentBlockType.ToolUse) {
    pendingInputJsonToolIdRef.current = contentBlock.id ?? null;
    // Reset accumulated input JSON for new tool_use block
    accumulatedInputJsonRef.current = '';
  } else if (contentBlock.type === ContentBlockType.Thinking) {
    // Mark the start so we can report "Thought for Ns" when the block stops.
    thinkingStartAtRef.current = Date.now();
  }

  if (blockIndex !== undefined) {
    activeBlockIndexRef.current = blockIndex;
  }

  // Push the new block onto the content array and record the active index.
  // This updater may run after the handler returns, or twice under StrictMode
  // (see the rule on flushPendingDeltas), so it only builds the new list and
  // sets the block-index refs.
  rt.set.setMessages(prev => prev.map(msg => {
    if (msg.uuid !== streamingMessageIdRef.current) return msg;

    const currentBlocks: AnyContentBlockDto[] = Array.isArray(msg.message?.content)
      ? [...msg.message!.content]
      : [];

    if (contentBlock.type === ContentBlockType.Text) {
      const newBlock: TextBlockDto = { type: ContentBlockType.Text, text: contentBlock.text ?? '' } as TextBlockDto;
      currentBlocks.push(newBlock);
      activeTextBlockIndexRef.current = currentBlocks.length - 1;
    } else if (contentBlock.type === ContentBlockType.ToolUse) {
      const newBlock: ToolUseBlockDto = {
        type: ContentBlockType.ToolUse,
        id: contentBlock.id ?? '',
        name: contentBlock.name ?? '',
        input: contentBlock.input ?? {},
      } as ToolUseBlockDto;
      currentBlocks.push(newBlock);
      activeToolUseBlockIndexRef.current = currentBlocks.length - 1;
    } else if (contentBlock.type === ContentBlockType.Thinking) {
      const newBlock: ThinkingBlockDto = { type: ContentBlockType.Thinking, thinking: contentBlock.thinking ?? '' } as ThinkingBlockDto;
      currentBlocks.push(newBlock);
      activeThinkingBlockIndexRef.current = currentBlocks.length - 1;
    }

    return { ...msg, message: { ...msg.message!, content: currentBlocks } };
  }));

  // Notify tool_use start (for Plan Mode detection etc.): once per block, and
  // to the callback of the latest render.
  if (contentBlock.type === ContentBlockType.ToolUse && contentBlock.name) {
    rt.latest.onToolUseStartRef.current?.(contentBlock.name);
  }
}

function stopContentBlock(rt: ChatStreamRuntime): void {
  const {
    activeBlockIndexRef, pendingTextRef, pendingThinkingRef, pendingInputJsonRef, pendingThinkingTokensRef,
    thinkingStartAtRef, streamingMessageIdRef, activeThinkingBlockIndexRef,
  } = rt.refs;
  activeBlockIndexRef.current = -1;
  // Flush any remaining delta for the completed block
  if (pendingTextRef.current || pendingThinkingRef.current || pendingInputJsonRef.current || pendingThinkingTokensRef.current !== null) {
    flushPendingDeltas(rt);
  }
  // Stamp the thinking block's duration once it closes. We key off
  // thinkingStartAtRef (set at the thinking content_block_start) rather
  // than activeThinkingBlockIndexRef, because the `assistant` event
  // arrives *before* this content_block_stop and resets the index ref —
  // so we instead find the latest not-yet-stamped thinking block.
  const startedAt = thinkingStartAtRef.current;
  if (startedAt !== null) {
    const durationMillis = Date.now() - startedAt;
    const msgId = streamingMessageIdRef.current;
    thinkingStartAtRef.current = null;
    activeThinkingBlockIndexRef.current = -1;
    if (msgId) {
      rt.set.setMessages(prev => prev.map(msg => (msg.uuid === msgId ? stampThinkingDuration(msg, durationMillis) : msg)));
    }
  }
}

function bufferDelta(rt: ChatStreamRuntime, delta: CliStreamDelta): void {
  const { pendingTextRef, pendingThinkingRef, pendingInputJsonRef } = rt.refs;

  // Handle text_delta
  if (delta.type === 'text_delta' && delta.text) {
    ensureStreamingPlaceholder(rt);
    pendingTextRef.current += delta.text;
    scheduleFlush(rt);
  }

  // Handle thinking_delta
  if (delta.type === 'thinking_delta' && delta.thinking) {
    ensureStreamingPlaceholder(rt);
    pendingThinkingRef.current += delta.thinking;
    scheduleFlush(rt);
  }

  // Handle input_json_delta (accumulates the tool_use input)
  if (delta.type === 'input_json_delta' && typeof delta.partial_json === 'string') {
    ensureStreamingPlaceholder(rt);
    pendingInputJsonRef.current += delta.partial_json;
    scheduleFlush(rt);
  }

  // Handle tool_use_delta (some backends may send this type)
  if (delta.type === 'tool_use_delta') {
    if (typeof delta.partial_json === 'string') {
      ensureStreamingPlaceholder(rt);
      pendingInputJsonRef.current += delta.partial_json;
      scheduleFlush(rt);
    }
  }
}
