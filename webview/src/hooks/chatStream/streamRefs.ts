import type { LoadedMessageDto } from '@/types';
import type { ApiRetryStatus, ChatStreamBridge, UseChatStreamOptions } from './types';

/** A mutable cell, the shape `useRef` returns. Created once per hook instance; only `current` changes. */
export interface Box<T> {
  current: T;
}

/**
 * Stream state the handlers read and write synchronously, outside React state:
 * a setState may apply later, but the next CLI event must see this one's effect
 * at once. The names are the hook's original ref names.
 */
export interface StreamRefs {
  // RAF throttling
  /** text_delta accumulated between frames. */
  pendingTextRef: Box<string>;
  /** thinking_delta accumulated between frames. */
  pendingThinkingRef: Box<string>;
  /** Accumulates input_json_delta between RAF frames. */
  pendingInputJsonRef: Box<string>;
  /** Full accumulated input JSON string of the current tool_use block. */
  accumulatedInputJsonRef: Box<string>;
  /**
   * id of the tool_use block whose input JSON is streaming: set at its
   * content_block_start, kept across frames, and cleared once the `assistant`
   * event has taken the turn's final input. Deltas are applied a frame later,
   * by which time that `assistant` event may already have reset the
   * active-block index — so every flush resolves its target by id instead of
   * by index (issue #232).
   */
  pendingInputJsonToolIdRef: Box<string | null>;
  /** Accumulated estimate from system/thinking_tokens (applied on RAF flush). */
  pendingThinkingTokensRef: Box<number | null>;
  /** Start time of the active thinking block (for measuring duration). */
  thinkingStartAtRef: Box<number | null>;
  rafIdRef: Box<number | null>;
  /** Works around async setState. */
  streamingMessageIdRef: Box<string | null>;
  optimisticTurnUserIdRef: Box<string | null>;
  /** Stream index of the content block currently streaming. */
  activeBlockIndexRef: Box<number>;
  /** Index of the active text block in the content array. */
  activeTextBlockIndexRef: Box<number>;
  /** Index of the active thinking block in the content array. */
  activeThinkingBlockIndexRef: Box<number>;
  /** Index of the active tool_use block in the content array. */
  activeToolUseBlockIndexRef: Box<number>;
  /** Length of the content array when the current turn started (merge baseline). */
  turnStartBlockCountRef: Box<number>;
  /**
   * CLI `message.id` the streaming placeholder currently stands for. The CLI
   * starts a NEW assistant message per turn while the placeholder lives until
   * `result`, so without this the second turn's payload overwrote the first
   * one's blocks — taking its tool_use with it, and stranding the tool_result
   * that referenced it as an empty bubble (issue #232).
   */
  streamingApiMessageIdRef: Box<string | null>;
  /** Tracks the tool_use_id of the Skill tool_result (for isSynthetic matching). */
  lastSkillToolUseIdRef: Box<string | null>;
  /** Model string from system/init. The result event has no top-level model, so this is used as the modelUsage lookup key. */
  currentModelRef: Box<string | null>;
  /**
   * A control_request command is in flight. It ends on its control_response,
   * not on `result` — the CLI never sends `result` for one (#270).
   */
  controlRequestPendingRef: Box<boolean>;
  /** The API retry on screen. Read on every CLI event, so clearing costs nothing while no retry is shown. */
  apiRetryRef: Box<ApiRetryStatus | null>;
}

export function createStreamRefs(): StreamRefs {
  return {
    pendingTextRef: { current: '' },
    pendingThinkingRef: { current: '' },
    pendingInputJsonRef: { current: '' },
    accumulatedInputJsonRef: { current: '' },
    pendingInputJsonToolIdRef: { current: null },
    pendingThinkingTokensRef: { current: null },
    thinkingStartAtRef: { current: null },
    rafIdRef: { current: null },
    streamingMessageIdRef: { current: null },
    optimisticTurnUserIdRef: { current: null },
    activeBlockIndexRef: { current: -1 },
    activeTextBlockIndexRef: { current: -1 },
    activeThinkingBlockIndexRef: { current: -1 },
    activeToolUseBlockIndexRef: { current: -1 },
    turnStartBlockCountRef: { current: 0 },
    streamingApiMessageIdRef: { current: null },
    lastSkillToolUseIdRef: { current: null },
    currentModelRef: { current: null },
    controlRequestPendingRef: { current: false },
    apiRetryRef: { current: null },
  };
}

/**
 * The latest options and messages, assigned on every render, for code that runs
 * later (event handlers, retry). Reading them here instead of closing over them
 * keeps the subscriptions and the returned actions stable.
 */
export interface LatestRefs {
  sessionIdRef: Box<string | null | undefined>;
  /** The chat shown before this window opened an empty one. It may still run, and its records are not the new chat's. */
  leftSessionIdRef: Box<string | null>;
  /** Reads the id reserved for the chat an empty window is starting; see `ownsPush`. */
  startingSessionIdRef: Box<UseChatStreamOptions['startingSessionId']>;
  onStreamStartRef: Box<UseChatStreamOptions['onStreamStart']>;
  onStreamEndRef: Box<UseChatStreamOptions['onStreamEnd']>;
  onErrorRef: Box<UseChatStreamOptions['onError']>;
  onSystemMessageRef: Box<UseChatStreamOptions['onSystemMessage']>;
  onControlRequestResultRef: Box<UseChatStreamOptions['onControlRequestResult']>;
  onToolUseStartRef: Box<UseChatStreamOptions['onToolUseStart']>;
  messagesRef: Box<LoadedMessageDto[]>;
  bridgeSendRef: Box<ChatStreamBridge['send']>;
}

export function createLatestRefs(send: ChatStreamBridge['send']): LatestRefs {
  return {
    sessionIdRef: { current: undefined },
    leftSessionIdRef: { current: null },
    startingSessionIdRef: { current: undefined },
    onStreamStartRef: { current: undefined },
    onStreamEndRef: { current: undefined },
    onErrorRef: { current: undefined },
    onSystemMessageRef: { current: undefined },
    onControlRequestResultRef: { current: undefined },
    onToolUseStartRef: { current: undefined },
    messagesRef: { current: [] },
    bridgeSendRef: { current: send },
  };
}
