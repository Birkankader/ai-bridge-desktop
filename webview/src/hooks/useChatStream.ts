import { useCallback, useState, useRef, useEffect } from 'react';
import { Context, getTextContent, LoadedMessageDto, Attachment, isImageAttachment, FileAttachment, FolderAttachment, ContextType } from '../types';
import type { TextBlockDto, ToolUseBlockDto, ThinkingBlockDto, ImageBlockDto, ImageSourceDto, AnyContentBlockDto } from '../dto/message/ContentBlockDto';
import { ContentBlockType } from '../dto/message/ContentBlockDto';
import { toInstance, LoadedMessageType, MessageRole } from '../dto/common';
import { parsePartialJson } from '../utils/parsePartialJson';
import { ErrorCode, MessageType, type ApiFailureKind, type RuntimeTaskSnapshot } from '@/shared';
import { parseControlRequestResult } from './controlRequestResult';
import { ApiRecoveryStoppedError } from './apiRecoveryStoppedError';
import type { ControlRequestResult, ControlResponseEvent } from './controlRequestResult';

/** Re-export for backwards compatibility */
export type { LoadedMessageDto as LoadedMessage } from '../types';

interface ModelUsageEntry {
  contextWindow?: number;
  maxOutputTokens?: number;
}

export interface ApiRecoveryStatus {
  phase: 'waiting' | 'compacting' | 'continuing' | 'failed';
  attempt: number;
  retryAt?: number;
  /** The failure being recovered from; absent for compaction the budget asked for. */
  kind?: ApiFailureKind;
  /** Automatic attempts allowed for this kind of failure. */
  maxAttempts?: number;
}

/**
 * The CLI retrying a failed API request on its own: its latest
 * `system/api_retry` event as it sent it, when that arrived, and when the
 * current run of retries began. The CLI reports nothing else until a request
 * gets through or it gives up, so this is all there is to show meanwhile.
 */
export interface ApiRetryStatus {
  event: Record<string, unknown>;
  receivedAt: number;
  since: number;
}

/**
 * Whether a CLI `user` entry will occupy a row of its own in the transcript.
 *
 * Most `user` entries the CLI streams mid-turn are plumbing: a `tool_result`
 * belongs to the tool call that requested it, and a skill-expanded prompt
 * belongs to the Skill invocation — `mergeToolResults` folds both into the
 * tool_use above and drops the standalone bubble. What is left is a plain text
 * entry the CLI authored on its own behalf, such as a Stop hook's feedback,
 * which does get its own bubble.
 *
 * Used to decide whether inserting the entry should close off the streaming
 * assistant message above it; splitting that bubble for an entry that renders
 * nothing would leave a visible seam for no reason.
 */
function rendersAsOwnBubble(message: LoadedMessageDto): boolean {
  // Folded into its Skill tool_use by mergeToolResults.
  if (message.sourceToolUseID) return false;

  const content = message.message?.content;
  if (typeof content === 'string') return content.trim().length > 0;
  if (!Array.isArray(content)) return false;

  // A tool_result block is folded into the tool call that requested it.
  if (content.some(b => b.type === ContentBlockType.ToolResult)) return false;

  return content.some(
    b => (b.type === ContentBlockType.Text && (b as TextBlockDto).text?.trim())
      || b.type === ContentBlockType.Image,
  );
}

/**
 * Resolve modelUsage entry for the currently running model.
 * The CLI's modelUsage dict may be keyed by a form that differs slightly
 * from the `model` string in the same result event (e.g. `claude-opus-4-7`
 * vs `claude-opus-4-7[1m]`), so we try direct match, variant-suffix strip,
 * alias contains, and a single-key fallback before giving up.
 */
function pickModelUsage(
  modelUsage: Record<string, ModelUsageEntry> | null | undefined,
  model: string | null | undefined,
): ModelUsageEntry | null {
  if (!modelUsage) return null;
  if (model && modelUsage[model]) return modelUsage[model];
  if (model) {
    const stripped = model.replace(/\[.*\]$/, '');
    if (stripped !== model && modelUsage[stripped]) return modelUsage[stripped];
    const lowered = model.toLowerCase();
    for (const alias of ['opus', 'sonnet', 'haiku']) {
      if (lowered.includes(alias) && modelUsage[alias]) return modelUsage[alias];
    }
    // Last chance: any key of modelUsage that shares a common stem with model
    for (const key of Object.keys(modelUsage)) {
      if (key && (model.startsWith(key) || key.startsWith(stripped))) return modelUsage[key];
    }
  }
  const keys = Object.keys(modelUsage);
  if (keys.length === 1) return modelUsage[keys[0]];
  return null;
}

export interface UseChatStreamOptions {
  /** Bridge taken from BridgeContext. Includes subscribe/send/isConnected. */
  bridge: {
    isConnected: boolean;
    send: (type: string, payload: Record<string, unknown>) => Promise<any>;
    subscribe: (type: string, handler: (message: IPCMessage) => void) => () => void;
  };
  /** Callback when a stream starts (for updating SessionContext state) */
  onStreamStart?: (messageId: string) => void;
  /** Callback when a stream ends */
  onStreamEnd?: (messageId: string) => void;
  /** Callback when an error occurs */
  onError?: (error: Error) => void;
  /** Callback when a system message is received */
  onSystemMessage?: (data: Record<string, unknown>) => void;
  /** Callback when a tool_use block starts (receives the tool name) */
  onToolUseStart?: (toolName: string) => void;
  /** Callback when the result of a slash command run via control_request arrives (#270) */
  onControlRequestResult?: (result: ControlRequestResult) => void;
}

export interface UseChatStreamReturn {
  messages: LoadedMessageDto[];
  isStreaming: boolean;
  streamingMessageId: string | null;
  error: Error | null;
  authDiagnosis: { envApiKeys: string[]; message: string } | null;

  // Local message manipulation (does not send anything)
  /** Returns the locally added user UUID, or undefined for an empty message. */
  addUserMessage: (content: string, context?: Context[], attachments?: Attachment[], queueOnly?: boolean) => string | undefined;
  /** Echo a command with no assistant turn — for control_request commands (#270). */
  addCommandEcho: (content: string) => void;
  clearMessages: () => void;
  loadMessages: (msgs: LoadedMessageDto[]) => void;
  prependOlderMessages: (msgs: LoadedMessageDto[]) => void;
  appendMessage: (message: LoadedMessageDto) => void;
  updateMessage: (id: string, updates: Partial<LoadedMessageDto>) => void;

  // Retry
  retry: (messageId: string) => void;

  // Streaming control
  /** Sets isStreaming = false. Sending over the bridge is ChatStreamContext's job. */
  stop: () => void;
  /** Surface a rejected bridge admission through the ordinary stream error UI. */
  reportSendError: (error: Error, userMessageId?: string) => void;
  /** Dismiss the stream error banner. */
  clearError: () => void;
  /** Reset all internal stream state (used by clear conversation, etc.) */
  resetStreamState: () => void;
  systemInit: Record<string, unknown> | null;
  contextWindowUsage: { totalTokens: number; contextWindow: number; maxOutputTokens: number } | null;
  apiRecoveryStatus: ApiRecoveryStatus | null;
  /** Set while the CLI retries a failed API request; cleared once anything else arrives. */
  apiRetry: ApiRetryStatus | null;
}



export function useChatStream(options: UseChatStreamOptions): UseChatStreamReturn {
  const [apiRecoveryStatus, setApiRecoveryStatus] = useState<ApiRecoveryStatus | null>(null);
  const [apiRetry, setApiRetry] = useState<ApiRetryStatus | null>(null);
  // Read on every CLI event, so clearing costs nothing while no retry is shown.
  const apiRetryRef = useRef<ApiRetryStatus | null>(null);
  const showApiRetry = useCallback((next: ApiRetryStatus | null) => {
    if (apiRetryRef.current === next) return;
    apiRetryRef.current = next;
    setApiRetry(next);
  }, []);
  const { bridge, onStreamStart, onStreamEnd, onError, onSystemMessage, onToolUseStart, onControlRequestResult } = options;

  const [messages, setMessages] = useState<LoadedMessageDto[]>([]);
  const [isStreaming, setIsStreaming] = useState(false);
  const [streamingMessageId, setStreamingMessageId] = useState<string | null>(null);
  const [error, setError] = useState<Error | null>(null);
  const [authDiagnosis, setAuthDiagnosis] = useState<{ envApiKeys: string[]; message: string } | null>(null);
  const [systemInit, setSystemInit] = useState<Record<string, unknown> | null>(null);
  const [contextWindowUsage, setContextWindowUsage] = useState<{
    totalTokens: number;
    contextWindow: number;
    maxOutputTokens: number;
  } | null>(null);

  // Refs for RAF throttling
  const pendingTextRef = useRef<string>('');
  const pendingThinkingRef = useRef<string>('');
  const pendingInputJsonRef = useRef<string>('');              // Accumulates input_json_delta between RAF frames
  const accumulatedInputJsonRef = useRef<string>('');          // Full accumulated input JSON string of the current tool_use block
  // id of the tool_use block the buffered input JSON belongs to. Deltas are
  // applied a frame later, by which time the `assistant` event for the same turn
  // may already have reset the active-block index — so the flush resolves its
  // target by id instead of by index (issue #232).
  const pendingInputJsonToolIdRef = useRef<string | null>(null);
  const pendingThinkingTokensRef = useRef<number | null>(null); // Accumulated estimate from system/thinking_tokens (applied on RAF flush)
  const thinkingStartAtRef = useRef<number | null>(null);      // Start time of the active thinking block (for measuring duration)
  const rafIdRef = useRef<number | null>(null);
  const streamingMessageIdRef = useRef<string | null>(null); // Works around async setState
  const optimisticTurnUserIdRef = useRef<string | null>(null);
  const activeBlockIndexRef = useRef<number>(-1);             // Stream index of the content block currently streaming
  const activeTextBlockIndexRef = useRef<number>(-1);         // Index of the active text block in the content array
  const activeThinkingBlockIndexRef = useRef<number>(-1);     // Index of the active thinking block in the content array
  const activeToolUseBlockIndexRef = useRef<number>(-1);      // Index of the active tool_use block in the content array
  const turnStartBlockCountRef = useRef<number>(0);           // Length of the content array when the current turn started (merge baseline)
  // CLI `message.id` the streaming placeholder currently stands for. The CLI
  // starts a NEW assistant message per turn while the placeholder lives until
  // `result`, so without this the second turn's payload overwrote the first
  // one's blocks — taking its tool_use with it, and stranding the tool_result
  // that referenced it as an empty bubble (issue #232).
  const streamingApiMessageIdRef = useRef<string | null>(null);
  const lastSkillToolUseIdRef = useRef<string | null>(null);    // Tracks the tool_use_id of the Skill tool_result (for isSynthetic matching)
  const currentModelRef = useRef<string | null>(null);          // Model string from system/init. The result event has no top-level model, so this is used as the modelUsage lookup key.

  // Stabilize callbacks via refs (avoids useEffect dependency churn)
  const onStreamStartRef = useRef(onStreamStart);
  const onStreamEndRef = useRef(onStreamEnd);
  const onErrorRef = useRef(onError);
  const onSystemMessageRef = useRef(onSystemMessage);
  const onControlRequestResultRef = useRef(onControlRequestResult);
  // A control_request command is in flight. It ends on its control_response,
  // not on `result` — the CLI never sends `result` for one (#270).
  const controlRequestPendingRef = useRef(false);
  onStreamStartRef.current = onStreamStart;
  onStreamEndRef.current = onStreamEnd;
  onErrorRef.current = onError;
  onSystemMessageRef.current = onSystemMessage;
  onControlRequestResultRef.current = onControlRequestResult;

  // Generate unique message ID
  const generateMessageId = useCallback(() => {
    return `msg-${Date.now()}-${Math.random().toString(36).substr(2, 9)}`;
  }, []);

  // Append a new message, inserting by timestamp order.
  // During streaming, CLI-internal messages (compact summaries, skill prompts, etc.)
  // may arrive after later messages. Timestamp-based insertion keeps correct order.
  //
  // `atEnd` opts out of that ordering for entries that belong wherever they
  // arrive: messages the user just composed here, and locally created assistant
  // placeholders. Their position is "after everything currently on screen",
  // which is a statement about arrival, not about the clock.
  const appendMessage = useCallback((message: LoadedMessageDto, atEnd = false) => {
    setMessages(prev => {
      if (atEnd) return [...prev, message];
      const ts = message.timestamp ? new Date(message.timestamp).getTime() : Infinity;
      // Fast path: most messages arrive in order (timestamp >= last message)
      const lastTs = prev.length > 0 && prev[prev.length - 1].timestamp
        ? new Date(prev[prev.length - 1].timestamp!).getTime()
        : 0;
      if (ts >= lastTs) {
        return [...prev, message];
      }
      // Out-of-order: find insertion point via binary search
      let lo = 0, hi = prev.length;
      while (lo < hi) {
        const mid = (lo + hi) >>> 1;
        const midTs = prev[mid].timestamp ? new Date(prev[mid].timestamp!).getTime() : 0;
        if (midTs <= ts) lo = mid + 1;
        else hi = mid;
      }
      const next = [...prev];
      next.splice(lo, 0, message);
      return next;
    });
  }, []);

  // Update an existing message
  const updateMessage = useCallback((id: string, updates: Partial<LoadedMessageDto>) => {
    setMessages(prev => prev.map(msg =>
      msg.uuid === id ? { ...msg, ...updates } : msg
    ));
  }, []);

  // RAF flush - batch update for delta accumulation
  const flushPendingDeltas = useCallback(() => {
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

    setMessages(prev => prev.map(msg => {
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
      // Resolve the target by the id captured when the delta was buffered, and
      // only fall back to the active index when no id is known. Resolving by
      // index alone dropped the delta whenever the `assistant` event reset the
      // index before this frame ran (issue #232).
      if (inputJsonDelta) {
        const pendingToolId = pendingInputJsonToolIdRef.current;
        let idx = pendingToolId
          ? currentBlocks.findIndex(
              b => b.type === ContentBlockType.ToolUse && (b as ToolUseBlockDto).id === pendingToolId,
            )
          : -1;
        if (idx < 0) idx = activeToolUseBlockIndexRef.current;

        if (idx >= 0 && idx < currentBlocks.length && currentBlocks[idx].type === ContentBlockType.ToolUse) {
          const block = currentBlocks[idx] as ToolUseBlockDto;
          // accumulatedInputJsonRef holds the full JSON string across all RAF frames
          accumulatedInputJsonRef.current += inputJsonDelta;
          const parsedInput = parsePartialJson(accumulatedInputJsonRef.current) ?? block.input;
          currentBlocks[idx] = { ...block, input: parsedInput };
        }
        // The buffered JSON has been applied (or had nowhere to go); either way it
        // must not leak into the next tool_use.
        pendingInputJsonToolIdRef.current = null;
      }

      return { ...msg, message: { ...msg.message!, content: currentBlocks } };
    }));
  }, []);

  // Schedule RAF flush
  const scheduleFlush = useCallback(() => {
    if (!rafIdRef.current) {
      rafIdRef.current = requestAnimationFrame(flushPendingDeltas);
    }
  }, [flushPendingDeltas]);

  // Start streaming helper - initializes all streaming refs
  const startStreaming = useCallback((messageId: string) => {
    setIsStreaming(true);
    setStreamingMessageId(messageId);
    streamingMessageIdRef.current = messageId;
    pendingTextRef.current = '';
    pendingThinkingRef.current = '';
    pendingInputJsonRef.current = '';
    accumulatedInputJsonRef.current = '';
    pendingThinkingTokensRef.current = null;
    thinkingStartAtRef.current = null;
    activeBlockIndexRef.current = -1;
    activeTextBlockIndexRef.current = -1;
    activeThinkingBlockIndexRef.current = -1;
    activeToolUseBlockIndexRef.current = -1;
    turnStartBlockCountRef.current = 0;
    onStreamStartRef.current?.(messageId);
  }, []);

  /**
   * Echo a command run over `control_request`, and show it working.
   *
   * This is `addUserMessage` minus the assistant placeholder. Both show the
   * command and both spin while the CLI works, but they end differently: a
   * normal turn ends on the `result` event, which a control_request never
   * emits — it is answered once by a `control_response` instead. So the
   * placeholder is created without an id to end on `result`, and the
   * control_response handler is what stops the spinner (#270). Wiring it to
   * `result` is what left it spinning forever.
   */
  const addCommandEcho = useCallback((content: string) => {
    const trimmed = content.trim();
    if (!trimmed) return;
    appendMessage({
      type: LoadedMessageType.User,
      uuid: generateMessageId(),
      timestamp: new Date().toISOString(),
      message: { role: MessageRole.User, content: trimmed } as LoadedMessageDto['message'],
    }, true);
    // Spin until the control_response lands. Nothing streams into this message,
    // so it stays an empty "working" row and is replaced by the answer.
    setIsStreaming(true);
    controlRequestPendingRef.current = true;
  }, [appendMessage, generateMessageId]);

  // Ensure a streaming placeholder assistant message exists.
  // Returns the current streamingMessageId (creating one if needed).
  const ensureStreamingPlaceholder = useCallback((): string => {
    if (streamingMessageIdRef.current) {
      return streamingMessageIdRef.current;
    }
    const assistantMessageId = generateMessageId();
    const assistantMessage: LoadedMessageDto = {
      type: LoadedMessageType.Assistant,
      uuid: assistantMessageId,
      timestamp: new Date().toISOString(),
      message: { role: MessageRole.Assistant, content: [] } as LoadedMessageDto['message'],
      isStreaming: true,
    };
    // Locally created placeholder for the reply starting now — always last.
    appendMessage(assistantMessage, true);
    startStreaming(assistantMessageId);
    return assistantMessageId;
  }, [generateMessageId, appendMessage, startStreaming]);

  // Close off the assistant message that is currently streaming, so whatever we
  // insert next lands *below* it and stays put.
  //
  // An assistant turn renders as a single element. While it is still open every
  // delta makes it taller, which pushes anything already sitting beneath it
  // further down the screen — the message appears to slide away from where it
  // belongs (#220 for a message the user typed, #211 for a Stop hook's feedback
  // arriving mid-turn). Sealing here means later deltas open a fresh assistant
  // bubble underneath, leaving the inserted message anchored where it landed.
  //
  // No-op when nothing is streaming, so callers can seal unconditionally.
  const sealStreamingAssistant = useCallback(() => {
    const streamingId = streamingMessageIdRef.current;
    if (!streamingId) return;
    if (pendingTextRef.current || pendingThinkingRef.current || pendingInputJsonRef.current) {
      flushPendingDeltas();
    }
    updateMessage(streamingId, { isStreaming: false });
    streamingMessageIdRef.current = null;
    setStreamingMessageId(null);
    activeBlockIndexRef.current = -1;
    activeTextBlockIndexRef.current = -1;
    activeThinkingBlockIndexRef.current = -1;
    activeToolUseBlockIndexRef.current = -1;
    turnStartBlockCountRef.current = 0;
    accumulatedInputJsonRef.current = '';
    streamingApiMessageIdRef.current = null;
  }, [flushPendingDeltas, updateMessage, setStreamingMessageId]);

  // End streaming helper
  const endStreaming = useCallback(() => {
    // Flush any remaining delta (including input JSON)
    if ((pendingTextRef.current || pendingThinkingRef.current || pendingInputJsonRef.current) && streamingMessageIdRef.current) {
      flushPendingDeltas();
    }
    if (rafIdRef.current) {
      cancelAnimationFrame(rafIdRef.current);
      rafIdRef.current = null;
    }

    const msgId = streamingMessageIdRef.current;
    if (msgId) {
      updateMessage(msgId, { isStreaming: false });
      onStreamEndRef.current?.(msgId);
    }

    setIsStreaming(false);
    setStreamingMessageId(null);
    streamingMessageIdRef.current = null;
    activeBlockIndexRef.current = -1;
    activeTextBlockIndexRef.current = -1;
    activeThinkingBlockIndexRef.current = -1;
    activeToolUseBlockIndexRef.current = -1;
    turnStartBlockCountRef.current = 0;
    accumulatedInputJsonRef.current = '';
    streamingApiMessageIdRef.current = null;
    showApiRetry(null);
  }, [flushPendingDeltas, updateMessage, showApiRetry]);

  // addUserMessage - local state manipulation only (no bridge.send)
  const addUserMessage = useCallback((content: string, context?: Context[], attachments?: Attachment[], queueOnly = false) => {
    if (!content.trim() && (!attachments || attachments.length === 0)) return;

    setError(null);
    setAuthDiagnosis(null);

    // Convert file/folder attachments into context
    const fileContexts: Context[] = (attachments ?? [])
      .filter(att => !isImageAttachment(att))
      .map(att => ({
        type: ContextType.File,
        path: (att as FileAttachment | FolderAttachment).absolutePath,
        content: att.displayLabel,
      }));
    const allContexts = [...(context ?? []), ...fileContexts];

    // Convert only images into ImageBlockDto
    // The isContentBlockArray() type guard is duck-typed, so plain objects pass too.
    // The ImageAttachments component only reads properties, so plain objects suffice.
    let messageContent: string | AnyContentBlockDto[];
    const imageAttachments = (attachments ?? []).filter(isImageAttachment);
    if (imageAttachments.length > 0) {
      const blocks: AnyContentBlockDto[] = [];
      if (content.trim()) {
        blocks.push({ type: ContentBlockType.Text, text: content.trim() } as TextBlockDto);
      }
      for (const att of imageAttachments) {
        blocks.push({
          type: ContentBlockType.Image,
          source: {
            type: 'base64',
            media_type: att.mimeType,
            data: att.base64,
          } as ImageSourceDto,
        } as ImageBlockDto);
      }
      messageContent = blocks;
    } else {
      messageContent = content.trim();
    }

    // Create user message in JSONL structure
    const userMessage: LoadedMessageDto = {
      type: LoadedMessageType.User,
      uuid: generateMessageId(),
      timestamp: new Date().toISOString(),
      message: { role: MessageRole.User, content: messageContent } as any,
      context: allContexts,
      ...(queueOnly || ((isStreaming || streamingMessageIdRef.current !== null) && !controlRequestPendingRef.current)
        ? { deliveryState: 'queued' as const } : {}),
    };
    appendMessage(userMessage, true);

    // While streaming, only add the user message (skip creating the assistant placeholder).
    // Sending to the backend is ChatStreamContext's job.
    // A pending control_request command is the exception: it spins without a
    // placeholder of its own, so a real turn started underneath it still needs
    // one — otherwise the reply would have nowhere to stream (#270).
    // A second send can arrive before React commits isStreaming. The active
    // placeholder ref is set synchronously, so never leave an orphan spinner.
    if (queueOnly || ((isStreaming || streamingMessageIdRef.current !== null) && !controlRequestPendingRef.current)) {
      return userMessage.uuid;
    }

    // Create assistant placeholder
    const assistantMessageId = generateMessageId();
    const assistantMessage: LoadedMessageDto = {
      type: LoadedMessageType.Assistant,
      uuid: assistantMessageId,
      timestamp: new Date().toISOString(),
      message: { role: MessageRole.Assistant, content: [] } as any,
      isStreaming: true,
    };
    appendMessage(assistantMessage, true);
    optimisticTurnUserIdRef.current = userMessage.uuid!;
    startStreaming(assistantMessageId);

    return userMessage.uuid;
  }, [isStreaming, generateMessageId, appendMessage, startStreaming]);

  // Clear messages
  const clearMessages = useCallback(() => {
    setMessages([]);
    setContextWindowUsage(null);
    setError(null);
    setAuthDiagnosis(null);
  }, []);

  // Load messages from raw JSONL entries.
  // LoadedMessageDto's @Type/@Transform decorators handle nested transformation automatically.
  const loadMessages = useCallback((msgs: LoadedMessageDto[]) => {
    const convertedMessages = msgs
      // .filter(raw => raw.type === LoadedMessageType.User || raw.type === LoadedMessageType.Assistant)
      .map(raw => toInstance(LoadedMessageDto, raw));

    setMessages(convertedMessages);
    setContextWindowUsage(null);
    setError(null);
    setAuthDiagnosis(null);
    console.log('[useChatStream] Loaded messages:', convertedMessages.length);

    // Restore usage from the last assistant message
    for (let i = convertedMessages.length - 1; i >= 0; i--) {
      const msg = convertedMessages[i];
      if (msg.type === LoadedMessageType.Assistant && msg.message?.usage) {
        const usage = msg.message.usage as {
          input_tokens?: number;
          output_tokens?: number;
          cache_creation_input_tokens?: number;
          cache_read_input_tokens?: number;
        };
        if (typeof usage.input_tokens === 'number') {
          setContextWindowUsage({
            totalTokens: usage.input_tokens
              + (usage.cache_creation_input_tokens ?? 0)
              + (usage.cache_read_input_tokens ?? 0),
            // On session load modelUsage (result-only) is unavailable, so the real contextWindow
            // is unknown. With 0 the gauge shows the accurate value after the first result. Do not
            // put an arbitrary 200k here: on a 1M model that shows usage inflated 5x.
            contextWindow: 0,
            maxOutputTokens: 0,
          });
          break;
        }
      }
    }
  }, []);

  const prependOlderMessages = useCallback((msgs: LoadedMessageDto[]) => {
    const convertedMessages = msgs.map(raw => toInstance(LoadedMessageDto, raw));
    setMessages(prev => {
      const existingUuids = new Set(prev.map(m => m.uuid).filter(Boolean));
      const filteredNew = convertedMessages.filter(m => !m.uuid || !existingUuids.has(m.uuid));
      return [...filteredNew, ...prev];
    });
  }, []);

  // Retry. Reads the messages and the bridge's send through refs: depending on
  // them would make a new retry on every streamed frame, and ChatStreamContext
  // passes it to every consumer.
  const messagesRef = useRef(messages);
  messagesRef.current = messages;
  const bridgeSendRef = useRef(bridge.send);
  bridgeSendRef.current = bridge.send;
  const retry = useCallback((messageId: string) => {
    const messages = messagesRef.current;
    const messageIndex = messages.findIndex(m => m.uuid === messageId);
    if (messageIndex === -1) return;

    // Find the last user message before this message
    let userMessage: LoadedMessageDto | null = null;
    for (let i = messageIndex; i >= 0; i--) {
      if (messages[i].type === LoadedMessageType.User) {
        userMessage = messages[i];
        break;
      }
    }

    if (userMessage) {
      // Remove messages from the failed one onwards
      setMessages(prev => prev.slice(0, messageIndex));
      // Re-add user message and trigger send
      const content = getTextContent(userMessage);
      addUserMessage(content, userMessage.context);
      // Also send via bridge
      bridgeSendRef.current(MessageType.SEND_MESSAGE, {
        content,
        context: userMessage.context || [],
      }).catch((err) => {
        console.error('[useChatStream] Error retrying message:', err);
        setError(err);
        endStreaming();
      });
    }
  }, [addUserMessage, endStreaming]);

  // Stop
  const stop = useCallback(() => {
    endStreaming();
  }, [endStreaming]);

  const reportSendError = useCallback((sendError: Error, userMessageId?: string) => {
    setError(sendError);
    setAuthDiagnosis(null);
    // Rejecting a follow-up must not end the turn that already owns the stream.
    if (userMessageId && optimisticTurnUserIdRef.current !== userMessageId) {
      setMessages(prev => prev.filter(message => message.uuid !== userMessageId));
      return;
    }
    onErrorRef.current?.(sendError);
    endStreaming();
  }, [endStreaming]);

  const clearError = useCallback(() => {
    setError(null);
    setAuthDiagnosis(null);
  }, []);

  // Reset all stream-related internal state (for clear conversation)
  const resetStreamState = useCallback(() => {
    optimisticTurnUserIdRef.current = null;
    setApiRecoveryStatus(null);
    showApiRetry(null);
    // NOTE: systemInit is NOT reset here — it is process-level state,
    // not session-level. system/init fires only once per CLI spawn.
    setContextWindowUsage(null);
    setIsStreaming(false);
    setStreamingMessageId(null);
    streamingMessageIdRef.current = null;
    streamingApiMessageIdRef.current = null;
    controlRequestPendingRef.current = false;
    pendingTextRef.current = '';
    pendingThinkingRef.current = '';
    pendingInputJsonRef.current = '';
    accumulatedInputJsonRef.current = '';
    activeBlockIndexRef.current = -1;
    activeTextBlockIndexRef.current = -1;
    activeThinkingBlockIndexRef.current = -1;
    activeToolUseBlockIndexRef.current = -1;
    turnStartBlockCountRef.current = 0;
    if (rafIdRef.current) {
      cancelAnimationFrame(rafIdRef.current);
      rafIdRef.current = null;
    }
  }, [showApiRetry]);

  // Subscribe to backend events
  useEffect(() => {
    const unsubscribeRecoveryStatus = bridge.subscribe(MessageType.API_RECOVERY_STATUS, (message) => {
      const status = message.payload as unknown as ApiRecoveryStatus | { phase: 'idle' } | undefined;
      if (!status || status.phase === 'idle') setApiRecoveryStatus(null);
      else if (['waiting', 'compacting', 'continuing', 'failed'].includes(status.phase)) {
        setApiRecoveryStatus(status);
        if (status.phase === 'compacting' || status.phase === 'continuing') setError(null);
      }
    });
    const unsubscribeContextBudget = bridge.subscribe(MessageType.CONTEXT_BUDGET, (message) => {
      const budget = message.payload;
      if (!budget || typeof budget.contextWindow !== 'number' || budget.contextWindow < 0 ||
        typeof budget.totalTokens !== 'number' || typeof budget.maxOutputTokens !== 'number') return;
      setContextWindowUsage({ totalTokens: budget.totalTokens, contextWindow: budget.contextWindow, maxOutputTokens: budget.maxOutputTokens });
    });
    // CLI_EVENT handler — the backend forwards all CLI events through this one channel
    const unsubscribeCliEvent = bridge.subscribe(MessageType.CLI_EVENT, (message) => {
      const cliEvent = message.payload as Record<string, unknown> | undefined;
      if (!cliEvent) return;

      const eventType = cliEvent.type as string | undefined;

      // ── system/api_retry ──
      // The CLI retries a failed request itself and says only this about it.
      // Anything else that arrives means a request got through.
      if (eventType === 'system' && cliEvent.subtype === 'api_retry') {
        const now = Date.now();
        showApiRetry({ event: cliEvent, receivedAt: now, since: apiRetryRef.current?.since ?? now });
      } else if (eventType !== 'system') {
        showApiRetry(null);
      }

      // ── control_response ──
      // Answers to the slash commands the CLI only accepts as a control_request
      // (`/reload-plugins`, `/btw` — #270). The CLI replies with structured data
      // instead of the report a terminal user would see, so render it as an
      // ordinary assistant turn. Responses to anyone else's control traffic
      // (permission prompts and the like) are matched out by request id.
      if (eventType === 'control_response') {
        const result = parseControlRequestResult(cliEvent as ControlResponseEvent);
        if (result) {
          appendMessage({
            type: LoadedMessageType.Assistant,
            uuid: generateMessageId(),
            timestamp: new Date().toISOString(),
            message: {
              role: MessageRole.Assistant,
              content: [{ type: ContentBlockType.Text, text: result.text }],
            } as LoadedMessageDto['message'],
            isStreaming: false,
          }, true);
          // The answer is in — this is the end of a control_request command, so
          // stop the spinner here. No `result` event is coming to do it.
          controlRequestPendingRef.current = false;
          setIsStreaming(false);
          onControlRequestResultRef.current?.(result);
        }
        return;
      }

      // ── system ──
      if (eventType === 'system') {
        if (cliEvent.subtype === 'init') {
          setSystemInit(cliEvent as Record<string, unknown>);
          // system/init arrives only once per CLI spawn and carries the exact model key (e.g. `claude-opus-4-8[1m]`).
          // It is reused as the modelUsage lookup key for result.
          if (typeof cliEvent.model === 'string') currentModelRef.current = cliEvent.model;
        }
        // Live thinking-token estimate: the CLI emits cumulative counts on a
        // dedicated `system/thinking_tokens` event (no block index — always the
        // currently active thinking block). Stash it for the next RAF flush so
        // it lands on the same frame as the thinking text deltas.
        if (cliEvent.subtype === 'thinking_tokens') {
          const estimate = cliEvent.estimated_tokens;
          if (typeof estimate === 'number') {
            pendingThinkingTokensRef.current = estimate;
            scheduleFlush();
          }
        }
        onSystemMessageRef.current?.(cliEvent as Record<string, unknown>);
        return;
      }

      // ── stream_event ──
      if (eventType === 'stream_event') {
        const innerEvent = cliEvent.event as Record<string, unknown> | undefined;
        if (!innerEvent) return;

        const streamEventType = innerEvent.type as string | undefined;
        const delta = innerEvent.delta as Record<string, unknown> | undefined;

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
          const startedApiMessageId = (innerEvent.message as { id?: string } | undefined)?.id;
          if (
            startedApiMessageId
            && streamingApiMessageIdRef.current
            && startedApiMessageId !== streamingApiMessageIdRef.current
          ) {
            sealStreamingAssistant();
          }
          if (startedApiMessageId) streamingApiMessageIdRef.current = startedApiMessageId;
          // Falls through: the event carries no delta, so the handlers below are
          // no-ops for it, and returning here would be a behaviour change beyond
          // the seal.
        }

        // content_block_start: a new content block begins
        if (streamEventType === 'content_block_start') {
          ensureStreamingPlaceholder();

          const contentBlock = innerEvent.content_block as { type: ContentBlockType; id?: string; name?: string; text?: string; thinking?: string; input?: Record<string, unknown> } | undefined;
          const blockIndex = innerEvent.index as number | undefined;
          if (!contentBlock) return;

          // Remember which tool_use the following input_json deltas belong to, so
          // a delayed flush can still find it after the index has been reset.
          if (contentBlock.type === ContentBlockType.ToolUse) {
            pendingInputJsonToolIdRef.current = contentBlock.id ?? null;
          }

          if (blockIndex !== undefined) {
            activeBlockIndexRef.current = blockIndex;
          }

          // Push the new block onto the content array and record the active index
          setMessages(prev => prev.map(msg => {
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
              // Reset accumulated input JSON for new tool_use block
              accumulatedInputJsonRef.current = '';
              // Notify tool_use start (for Plan Mode detection etc.)
              if (contentBlock.name) {
                onToolUseStart?.(contentBlock.name);
              }
            } else if (contentBlock.type === ContentBlockType.Thinking) {
              const newBlock: ThinkingBlockDto = { type: ContentBlockType.Thinking, thinking: contentBlock.thinking ?? '' } as ThinkingBlockDto;
              currentBlocks.push(newBlock);
              activeThinkingBlockIndexRef.current = currentBlocks.length - 1;
              // Mark the start so we can report "Thought for Ns" when the block stops.
              thinkingStartAtRef.current = Date.now();
            }

            return { ...msg, message: { ...msg.message!, content: currentBlocks } };
          }));
          return;
        }

        // content_block_stop: the current block ends
        if (streamEventType === 'content_block_stop') {
          activeBlockIndexRef.current = -1;
          // Flush any remaining delta for the completed block
          if (pendingTextRef.current || pendingThinkingRef.current || pendingInputJsonRef.current || pendingThinkingTokensRef.current !== null) {
            flushPendingDeltas();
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
              setMessages(prev => prev.map(msg => {
                if (msg.uuid !== msgId) return msg;
                const blocks = Array.isArray(msg.message?.content) ? [...msg.message!.content] : [];
                for (let i = blocks.length - 1; i >= 0; i--) {
                  const block = blocks[i];
                  if (block.type === ContentBlockType.Thinking && (block as ThinkingBlockDto).durationMillis === undefined) {
                    blocks[i] = { ...(block as ThinkingBlockDto), durationMillis };
                    return { ...msg, message: { ...msg.message!, content: blocks } };
                  }
                }
                return msg;
              }));
            }
          }
          return;
        }

        // Handle content_block_delta
        if (!delta) return;

        // Handle text_delta
        if (delta.type === 'text_delta' && delta.text) {
          ensureStreamingPlaceholder();
          pendingTextRef.current += delta.text as string;
          scheduleFlush();
        }

        // Handle thinking_delta
        if (delta.type === 'thinking_delta' && delta.thinking) {
          ensureStreamingPlaceholder();
          pendingThinkingRef.current += delta.thinking as string;
          scheduleFlush();
        }

        // Handle input_json_delta (accumulates the tool_use input)
        if (delta.type === 'input_json_delta' && typeof delta.partial_json === 'string') {
          ensureStreamingPlaceholder();
          pendingInputJsonRef.current += delta.partial_json;
          scheduleFlush();
        }

        // Handle tool_use_delta (some backends may send this type)
        if (delta.type === 'tool_use_delta') {
          if (typeof delta.partial_json === 'string') {
            ensureStreamingPlaceholder();
            pendingInputJsonRef.current += delta.partial_json;
            scheduleFlush();
          }
        }
        return;
      }

      // ── assistant ──
      // Emitted once per turn in the agent loop, containing only that turn's content.
      // Replaces the current turn's streaming blocks with the final version while keeping earlier turns' blocks.
      if (eventType === 'assistant') {
        // Sub-agent assistant events → convert to progress (same shape as history load)
        if ((cliEvent as any).parent_tool_use_id) {
          const progressEntry: LoadedMessageDto = {
            type: LoadedMessageType.Progress,
            uuid: (cliEvent as any).uuid || generateMessageId(),
            parentToolUseID: (cliEvent as any).parent_tool_use_id as string,
            data: {
              type: 'agent_progress',
              message: {
                type: 'assistant',
                message: cliEvent.message as any,
                uuid: (cliEvent as any).uuid,
                timestamp: (cliEvent as any).timestamp,
              },
            },
            timestamp: (cliEvent as any).timestamp ?? new Date().toISOString(),
          };
          appendMessage(progressEntry);
          return;
        }

        const assistantMessage = cliEvent.message as Record<string, unknown> | undefined;
        if (!assistantMessage) return;

        // Preserve top-level API-error metadata. Rate limits and auth failures
        // arrive as a synthetic assistant entry carrying the markers next to
        // `message` (not inside it), which the renderers use to show the
        // auto-resume action / login CTA.
        //
        // The CLI spells these two ways for the SAME entry: the live stdout event
        // uses snake_case (`is_api_error_message`), while the JSONL it writes for
        // the same uuid uses camelCase (`isApiErrorMessage`). Reading only
        // camelCase dropped the marker on the live path, so a usage-limit notice
        // rendered as ordinary text with no auto-resume button — and then appeared
        // correctly after a reload, because that path re-reads the JSONL.
        const apiErrorFields = {
          isApiErrorMessage: (cliEvent.isApiErrorMessage ?? cliEvent.is_api_error_message) as boolean | undefined,
          apiErrorStatus: (cliEvent.apiErrorStatus ?? cliEvent.api_error_status) as number | undefined,
          error: cliEvent.error as string | undefined,
        };

        const messageId = assistantMessage.id as string;
        const incomingContent = assistantMessage.content;
        const assistantUsage = assistantMessage.usage as {
          input_tokens?: number;
          output_tokens?: number;
          cache_creation_input_tokens?: number;
          cache_read_input_tokens?: number;
        } | null;
        if (assistantUsage && typeof assistantUsage.input_tokens === 'number') {
          // Current context is the latest main-agent request's input, not
          // cumulative billing usage or the output generated by that request.
          setContextWindowUsage(prev => ({
            totalTokens: assistantUsage.input_tokens!
              + (assistantUsage.cache_creation_input_tokens ?? 0)
              + (assistantUsage.cache_read_input_tokens ?? 0),
            contextWindow: prev?.contextWindow ?? 0,
            maxOutputTokens: prev?.maxOutputTokens ?? 0,
          }));
        }

        if (!incomingContent || !Array.isArray(incomingContent)) return;
        const finalTurnBlocks = incomingContent as AnyContentBlockDto[];

        // Capture the streaming placeholder id BEFORE calling setMessages. React may
        // flush the updater callback after this handler returns, and for local slash
        // commands like /context — where `assistant` and `result` arrive back-to-back
        // with no partial stream_events — result's endStreaming() nulls
        // streamingMessageIdRef.current in between. Reading the ref inside the callback
        // would then match nothing and drop the finished content (#196).
        // A turn that runs tools does not end at `result` — the CLI keeps going,
        // and every continuation is a NEW assistant message with its own
        // `message.id`. The placeholder, though, lives until `result`, so both
        // messages resolved to the same `streamingId` and the second payload
        // replaced the first one's blocks instead of following them.
        //
        // What was lost that way was the earlier turn's `tool_use`. Its
        // `tool_result` still arrived, found no tool call to fold into, and was
        // left as a bubble with nothing in it — one per overwritten turn, which
        // is why they came in runs (issue #232). Reloading the session fixed it,
        // because the JSONL keeps each assistant message as its own entry.
        //
        // So a new `message.id` seals the placeholder and starts a fresh entry:
        // the same shape the reload path produces, arrived at live.
        if (
          messageId
          && streamingMessageIdRef.current
          && streamingApiMessageIdRef.current
          && messageId !== streamingApiMessageIdRef.current
        ) {
          sealStreamingAssistant();
          ensureStreamingPlaceholder();
          streamingApiMessageIdRef.current = messageId;
        }

        const streamingId = streamingMessageIdRef.current;
        if (streamingId) {
          // Flush any pending deltas before replacing
          if (pendingTextRef.current || pendingThinkingRef.current || pendingInputJsonRef.current) {
            flushPendingDeltas();
          }

          // Replace current turn's streaming blocks with final blocks.
          // Blocks before turnStartBlockCountRef are from previous turns and must be preserved.
          const turnStart = turnStartBlockCountRef.current;

          setMessages(prev => prev.map(msg => {
            if (msg.uuid !== streamingId) return msg;

            const existingBlocks: AnyContentBlockDto[] = Array.isArray(msg.message?.content)
              ? [...msg.message!.content]
              : [];

            // Preserve blocks from previous turns, replace current turn's blocks
            const preservedBlocks = existingBlocks.slice(0, turnStart);
            // A tool_use in the final payload can carry an empty `input` while the
            // streamed input_json deltas already assembled the real arguments —
            // the CLI emits this event mid-turn, before the tool call is complete.
            // Replacing blindly would blank the tool card (issue #232), so keep
            // whichever side actually has arguments.
            const mergedBlocks = [...preservedBlocks, ...finalTurnBlocks.map(block => {
              if (block.type !== ContentBlockType.ToolUse) return block;
              const incoming = block as ToolUseBlockDto;
              if (incoming.input && Object.keys(incoming.input).length > 0) return block;
              const streamed = existingBlocks.find(
                b => b.type === ContentBlockType.ToolUse && (b as ToolUseBlockDto).id === incoming.id,
              ) as ToolUseBlockDto | undefined;
              if (!streamed?.input || Object.keys(streamed.input).length === 0) return block;
              return { ...incoming, input: streamed.input };
            })];

            // Update turnStartBlockCount for the next turn
            turnStartBlockCountRef.current = mergedBlocks.length;

            return {
              ...msg,
              message: { ...msg.message!, content: mergedBlocks },
              isStreaming: false,
              message_id: messageId,
              ...apiErrorFields,
            };
          }));

          // Reset active block indices (this turn is done, next turn may start new blocks)
          activeBlockIndexRef.current = -1;
          activeTextBlockIndexRef.current = -1;
          activeThinkingBlockIndexRef.current = -1;
          activeToolUseBlockIndexRef.current = -1;
          accumulatedInputJsonRef.current = '';
          // NOTE: streamingMessageIdRef is NOT reset here - next turn's stream_event
          // may continue with the same message. Only result resets it.
        } else {
          // Add a new message (arrived directly without streaming)
          const newAssistantMessage: LoadedMessageDto = {
            type: LoadedMessageType.Assistant,
            uuid: generateMessageId(),
            timestamp: new Date().toISOString(),
            message: { role: MessageRole.Assistant, content: finalTurnBlocks } as LoadedMessageDto['message'],
            isStreaming: false,
            message_id: messageId,
            ...apiErrorFields,
          };
          appendMessage(newAssistantMessage);
        }
        return;
      }

      // ── result ──
      if (eventType === 'result') {
        const errorData = cliEvent.error as { code?: string; message?: string; details?: string } | null;

        // Flush the remaining buffer
        if ((pendingTextRef.current || pendingThinkingRef.current || pendingInputJsonRef.current) && streamingMessageIdRef.current) {
          flushPendingDeltas();
        }

        // Error handling
        if (errorData) {
          const err = new Error(errorData.message || 'Unknown error');
          setError(err);
          onErrorRef.current?.(err);
        }

        // Update contextWindow/maxOutputTokens from modelUsage on the result event.
        // The result event has no top-level model, so the lookup key is primarily the
        // currentModelRef saved from system/init. modelUsage keys match the init model exactly
        // (e.g. both `claude-opus-4-8[1m]`). Fuzzy matching is kept just in case.
        const modelUsage = cliEvent.modelUsage as Record<string, { contextWindow?: number; maxOutputTokens?: number }> | null;
        const currentModel = (cliEvent.model as string | null) ?? currentModelRef.current;
        const modelData = pickModelUsage(modelUsage, currentModel);
        if (modelData) {
          setContextWindowUsage(prev => ({
            totalTokens: prev?.totalTokens ?? 0,
            contextWindow: modelData.contextWindow ?? prev?.contextWindow ?? 0,
            maxOutputTokens: modelData.maxOutputTokens ?? prev?.maxOutputTokens ?? 0,
          }));
        } else if (modelUsage && currentModel) {
          console.warn('[useChatStream] modelUsage key miss for', currentModel, 'keys:', Object.keys(modelUsage));
        }

        // End streaming
        endStreaming();
        return;
      }

      // ── progress ──
      if (eventType === 'progress') {
        const progressEntry: LoadedMessageDto = {
          type: LoadedMessageType.Progress,
          uuid: (cliEvent.uuid as string) || generateMessageId(),
          parentToolUseID: cliEvent.parentToolUseID as string,
          data: cliEvent.data as any,
          timestamp: (cliEvent.timestamp as string) ?? new Date().toISOString(),
        };
        appendMessage(progressEntry);
        return;
      }

      // ── user (NEW — user message sent from another tab/source) ──
      if (eventType === 'user') {
        // CLI replay is a consumption acknowledgement. Backend admission owns
        // the visible prompt, so this must not create a duplicate user bubble.
        if (cliEvent.isReplay === true) return;
        // Sub-agent user events → convert to progress (same shape as history load)
        if ((cliEvent as any).parent_tool_use_id) {
          const progressEntry: LoadedMessageDto = {
            type: LoadedMessageType.Progress,
            uuid: (cliEvent as any).uuid || generateMessageId(),
            parentToolUseID: (cliEvent as any).parent_tool_use_id as string,
            data: {
              type: 'agent_progress',
              message: {
                type: 'user',
                message: cliEvent.message as any,
                uuid: (cliEvent as any).uuid,
                timestamp: (cliEvent as any).timestamp,
              },
            },
            timestamp: (cliEvent as any).timestamp ?? new Date().toISOString(),
          };
          appendMessage(progressEntry);
          return;
        }

        const userMsg = cliEvent.message as Record<string, unknown> | undefined;
        if (userMsg) {
          // Derive sourceToolUseID for isSynthetic skill-expanded prompts.
          // CLI streaming doesn't include sourceToolUseID, but sends events in order:
          //   1. user (tool_result for Skill, with tool_use_result.commandName)
          //   2. user (isSynthetic=true, the expanded skill prompt)
          // We track the tool_use_id from step 1 and apply it in step 2.
          let sourceToolUseID = (cliEvent as any).sourceToolUseID as string | undefined;

          const toolUseResult = (cliEvent as any).tool_use_result as { commandName?: string } | undefined;
          const msgContent = userMsg.content;
          if (toolUseResult?.commandName && Array.isArray(msgContent)) {
            // Step 1: tool_result for a Skill call — remember its tool_use_id
            const toolResultBlock = (msgContent as Array<Record<string, unknown>>).find(b => b.type === 'tool_result');
            if (toolResultBlock?.tool_use_id) {
              lastSkillToolUseIdRef.current = toolResultBlock.tool_use_id as string;
            }
          } else if ((cliEvent as any).isSynthetic && lastSkillToolUseIdRef.current) {
            // Step 2: isSynthetic user message right after — link to the Skill tool_use
            sourceToolUseID = lastSkillToolUseIdRef.current;
            lastSkillToolUseIdRef.current = null;
          } else {
            lastSkillToolUseIdRef.current = null;
          }

          // Keep the CLI's own timestamp. appendMessage inserts by timestamp, so
          // stamping the arrival time here would strand late-arriving CLI-internal
          // entries — notably the compact summary, which the CLI emits after the
          // assistant messages that follow it — at the end of the list (#220).
          const cliTimestamp = (cliEvent as any).timestamp as string | undefined;
          const userMessage: LoadedMessageDto = {
            type: LoadedMessageType.User,
            uuid: (cliEvent as any).uuid || generateMessageId(),
            timestamp: cliTimestamp ?? new Date().toISOString(),
            message: userMsg as unknown as LoadedMessageDto['message'],
            sourceToolUseID,
            isSynthetic: (cliEvent as any).isSynthetic === true ? true : undefined,
            isCompactSummary: (cliEvent as any).isCompactSummary === true ? true : undefined,
            isVisibleInTranscriptOnly: (cliEvent as any).isVisibleInTranscriptOnly === true ? true : undefined,
            origin: (cliEvent as any).origin,
          };
          // Anything the CLI stamped belongs where its clock says, not where it
          // happened to arrive. The compact summary was the first case we hit
          // (#220), but it is not the only one: a Stop hook's feedback is emitted
          // as a synthetic `user` entry when the hook fires, yet reaches us after
          // the next turn has already started, so arrival order pins it to the
          // bottom and it accumulates there over repeated cycles (#211). Sorting
          // on the CLI timestamp covers both, and every future CLI-internal entry
          // that arrives late, without needing a flag per kind.
          //
          // Entries with no CLI timestamp are ours, not the CLI's — they have no
          // clock to sort by, so they keep arrival order (see appendMessage).
          appendMessage(userMessage, !cliTimestamp);

          // A CLI entry that renders as its own bubble mid-turn needs the open
          // assistant message closed off, or every following delta pushes it
          // down the screen (#211). Tool results and skill prompts are folded
          // into the tool call above by mergeToolResults, so they never occupy
          // a row of their own and must not split the bubble.
          if (rendersAsOwnBubble(userMessage)) {
            sealStreamingAssistant();
          }
        }
        return;
      }

      // ── Unsupported type — avoid crashing ──
      console.log('[useChatStream] Unhandled CLI_EVENT type:', eventType, cliEvent);
    });

    // SERVICE_ERROR handler — process spawn/close errors (the backend's own event, not a CLI event)
    const unsubscribeServiceError = bridge.subscribe(MessageType.SERVICE_ERROR, (message) => {
      const payload = message.payload;
      const errorType = payload?.type as string | undefined;
      const reason = payload?.reason as string | undefined;
      const errorField = payload?.error as string | undefined;

      // Two payload shapes are supported:
      // Shape 1 (close handler): { type: 'CLI_EXIT_ERROR', reason: '...', error: '...' }
      // Shape 2 (spawn error):   { error: '...' }
      const errorMessage = reason || errorField || 'Unknown service error';
      const recoveryKind = payload?.errorCode === ErrorCode.API_RECOVERY_STOPPED ? payload.kind as ApiFailureKind | undefined : undefined;
      const err = recoveryKind
        ? new ApiRecoveryStoppedError(errorMessage, recoveryKind)
        : new Error(
          errorType
            ? `Service error: ${errorType} - ${errorMessage}`
            : `Service error: ${errorMessage}`
        );
      setError(err);
      onErrorRef.current?.(err);
      endStreaming();
    });

    // AUTH_ERROR_DIAGNOSIS handler — env API key diagnostics on an auth error
    const unsubscribeAuthDiagnosis = bridge.subscribe(MessageType.AUTH_ERROR_DIAGNOSIS, (message) => {
      const payload = message.payload as { envApiKeys: string[]; message: string } | undefined;
      if (payload?.envApiKeys?.length) {
        setAuthDiagnosis(payload);
      }
    });

    // Local task metadata is separate from untouched CLI events. A replaced or
    // cancelled pending prompt was never executed, so remove its optimistic row.
    const unsubscribeQueue = bridge.subscribe(MessageType.TASK_QUEUE_CHANGED, (message: IPCMessage) => {
      const snapshot = message.payload as unknown as RuntimeTaskSnapshot;
      if (!Array.isArray(snapshot?.tasks)) return;
      const changed = snapshot.changedTask;
      const queuedIds = new Set(snapshot.tasks.filter(task => task.state === 'queued').map(task => task.userMessageId));
      setMessages(prev => {
        const next = prev.filter(row => !(changed?.state === 'cancelled' && changed.userMessageId === row.uuid
          && (changed.startedAt === undefined || row.deliveryState === 'queued'))).map(row =>
          row.uuid && queuedIds.has(row.uuid) && row.deliveryState !== 'queued' ? { ...row, deliveryState: 'queued' as const } : row);
        // If startup fails before the admitted echo, show the attempted prompt
        // beside its service error instead of leaving it hidden as queued.
        const failed = changed?.state === 'failed' && changed.userMessageId
          ? next.find(row => row.uuid === changed.userMessageId && row.deliveryState === 'queued') : undefined;
        return failed ? [...next.filter(row => row !== failed), { ...failed, deliveryState: undefined }] : next;
      });
    });

    // The backend echoes queued messages to peer views, and admitted messages
    // to every view. Stable IDs deduplicate the sender's optimistic copy.
    const unsubscribeUserBroadcast = bridge.subscribe(MessageType.USER_MESSAGE_BROADCAST, (message: IPCMessage) => {
      const content = (message.payload?.content as string) || '';
      const attachments = message.payload?.attachments as Array<{ type: string; fileName?: string; folderName?: string; mimeType?: string; base64?: string; absolutePath?: string }> | undefined;
      if (!content && !attachments?.length) return;
      const queued = message.payload?.deliveryState === 'queued';
      const uuid = (message.payload?.userMessageId as string) || generateMessageId();
      const images = attachments?.filter(attachment => attachment.type === 'image') ?? [];

      const userMessage: LoadedMessageDto = {
        type: LoadedMessageType.User,
        uuid,
        timestamp: new Date().toISOString(),
        message: { role: MessageRole.User, content: images.length ? [
          ...(content ? [{ type: 'text', text: content }] : []),
          ...images.map(image => ({ type: 'image', source: { type: 'base64', media_type: image.mimeType, data: image.base64 } })),
        ] : content } as any,
        context: attachments?.filter(attachment => attachment.type !== 'image').map(attachment => ({
          type: ContextType.File, path: attachment.absolutePath, content: attachment.fileName || attachment.folderName || '',
        })),
        ...(queued ? { deliveryState: 'queued' as const } : {}),
      };
      if (message.payload?.steering === true) sealStreamingAssistant();
      if (!queued) optimisticTurnUserIdRef.current = uuid;
      // Capture the placeholder now: a later delta may create a different one
      // before React evaluates this update.
      const placeholderId = streamingMessageIdRef.current;
      setMessages(prev => {
        const existing = prev.find(row => row.uuid === uuid);
        if (!existing) return [...prev, userMessage];
        if (queued) return prev.map(row => row.uuid === uuid
          ? message.payload?.queueUpdated === true
            ? { ...userMessage, timestamp: row.timestamp }
            : { ...row, deliveryState: 'queued' as const }
          : row);
        if (!existing.deliveryState) return prev;
        const delivered = { ...existing, deliveryState: undefined, timestamp: userMessage.timestamp };
        // A globally queued first send may have an empty optimistic placeholder.
        // Keep that placeholder after its send without touching an active reply.
        const placeholder = prev.find(row => row.uuid === placeholderId && Array.isArray(row.message?.content) && row.message.content.length === 0);
        return [...prev.filter(row => row.uuid !== uuid && row !== placeholder), delivered, ...(placeholder ? [placeholder] : [])];
      });
    });

    // STREAM_END handler — safety net for stream termination
    // Cleans up streaming state even when neither result nor SERVICE_ERROR arrived
    const unsubscribeStreamEnd = bridge.subscribe(MessageType.STREAM_END, () => {
      if (streamingMessageIdRef.current) {
        console.warn('[useChatStream] STREAM_END received while still streaming — ending stream as safety net');
        endStreaming();
      }
    });

    /*
     * The uuid the CLI recorded for the send whose turn just ended (#356).
     *
     * The CLI never echoes user messages back, so a send shown from this app's
     * own copy carries an id it minted here — and no CLI command accepts that
     * id. Attaching the real one lets the per-send actions work on the message
     * the user is looking at, instead of only after the session is reopened.
     *
     * Attached rather than substituted: replacing `uuid` would change the React
     * key and the section identity mid-session, which would reset things like a
     * collapsed reply under the user for no visible reason.
     */
    const unsubscribeSendRecorded = bridge.subscribe(MessageType.SEND_RECORDED, (message: IPCMessage) => {
      const payload = message.payload as
        | { uuid?: string; canRewind?: boolean; text?: string }
        | undefined;
      if (!payload?.uuid) return;
      setMessages(prev => {
        /*
         * Matched on the prompt text, not on position.
         *
         * "The last send" is not the send this turn belongs to: a `/model`
         * switch during the turn writes three more entries that read as sends,
         * and matching by position attached the uuid to one of those, leaving
         * the actual message without one — its menu then showed only "collapse".
         *
         * Only messages the webview is still holding under a locally minted id
         * are candidates: anything read from the transcript already carries the
         * CLI's own uuid and must not be relabelled.
         */
        const wanted = (payload.text ?? '').trim();
        if (!wanted) return prev;
        for (let i = prev.length - 1; i >= 0; i--) {
          const candidate = prev[i];
          if (candidate.type !== LoadedMessageType.User) continue;
          if (candidate.cliUuid) continue;
          if (candidate.deliveryState === 'queued') continue;
          if (!candidate.uuid?.startsWith('msg-')) continue;
          if (getTextContent(candidate).trim() !== wanted) continue;
          const updated = [...prev];
          updated[i] = { ...candidate, cliUuid: payload.uuid, canRewind: payload.canRewind };
          return updated;
        }
        return prev;
      });
    });

    // Cleanup
    return () => {
      unsubscribeRecoveryStatus();
      unsubscribeContextBudget();
      unsubscribeCliEvent();
      unsubscribeServiceError();
      unsubscribeAuthDiagnosis();
      unsubscribeUserBroadcast();
      unsubscribeQueue();
      unsubscribeStreamEnd();
      unsubscribeSendRecorded();
    };
  // bridge.subscribe is stable since it is useBridge's useCallback([], []).
  // The other callbacks are stabilized via refs, so they are excluded from the deps.
  // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [bridge.subscribe]);

  // Do not flush a buffered stream after the view is gone.
  useEffect(() => {
    return () => {
      if (rafIdRef.current) {
        cancelAnimationFrame(rafIdRef.current);
      }
    };
  }, []);

  return {
    apiRecoveryStatus,
    apiRetry,
    messages,
    isStreaming,
    streamingMessageId,
    error,
    authDiagnosis,
    addUserMessage,
    addCommandEcho,
    clearMessages,
    loadMessages,
    prependOlderMessages,
    appendMessage,
    updateMessage,
    retry,
    stop,
    reportSendError,
    clearError,
    resetStreamState,
    systemInit,
    contextWindowUsage,
  };
}
