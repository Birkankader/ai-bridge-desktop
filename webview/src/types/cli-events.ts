import type { LoadedMessageDto } from './index';

/** CLI control_request event payload received via CLI_EVENT message */
export interface CliControlRequestEvent {
  type: 'control_request';
  request_id: string;
  request: {
    subtype: string;
    tool_name?: string;
    tool_use_id?: string;
    input?: Record<string, unknown>;
    description?: string;
    [key: string]: unknown;
  };
}

/**
 * A CLI stdout event as the backend forwards it in a CLI_EVENT payload, unedited.
 * Only `type` and `subtype` are common to every event; the rest is per kind.
 * The interfaces below name the fields useChatStream reads; every other field
 * is still there and still passed on as the CLI sent it.
 */
export interface CliEventPayload {
  type?: string;
  subtype?: string;
  [key: string]: unknown;
}

/** Token counts the API reports on a message (`message.usage`). */
export interface CliApiUsage {
  input_tokens?: number;
  output_tokens?: number;
  cache_creation_input_tokens?: number;
  cache_read_input_tokens?: number;
}

/** The API message an `assistant` or `user` event carries in `message`. */
export interface CliApiMessage {
  id?: string;
  role: string;
  content: unknown;
  usage?: CliApiUsage | null;
  [key: string]: unknown;
}

/** Fields `assistant` and `user` events share. */
interface CliTranscriptEvent extends CliEventPayload {
  uuid?: string;
  timestamp?: string;
  /** The sub-agent's Task tool_use id when the entry comes from a sub-agent; null otherwise. */
  parent_tool_use_id?: string | null;
  message?: CliApiMessage;
}

/** `{type:"assistant"}`. The API-error markers come snake_case on stdout, camelCase in the JSONL. */
export interface CliAssistantEvent extends CliTranscriptEvent {
  type: 'assistant';
  isApiErrorMessage?: boolean;
  is_api_error_message?: boolean;
  apiErrorStatus?: number;
  api_error_status?: number;
  error?: string;
}

/** `{type:"user"}`: tool results, skill prompts, hook feedback, replays of our own sends. */
export interface CliUserEvent extends CliTranscriptEvent {
  type: 'user';
  isReplay?: boolean;
  isSynthetic?: boolean;
  isCompactSummary?: boolean;
  isVisibleInTranscriptOnly?: boolean;
  sourceToolUseID?: string;
  /** Tool-specific result object (a Skill call carries `commandName`); other tools send other shapes. */
  tool_use_result?: unknown;
  origin?: LoadedMessageDto['origin'];
}

/** `{type:"progress"}`: a hook or sub-agent progress entry, kept as the JSONL has it. */
export interface CliProgressEvent extends CliEventPayload {
  type: 'progress';
  uuid?: string;
  parentToolUseID?: string;
  timestamp?: string;
  data?: LoadedMessageDto['data'];
}

/** `{type:"system"}` (`init`, `thinking_tokens`, `api_retry`, `status`, ...). */
export interface CliSystemEvent extends CliEventPayload {
  type: 'system';
  model?: unknown;
  estimated_tokens?: unknown;
}

/** The error object a failed `result` carries. */
export interface CliResultError {
  code?: string;
  message?: string;
  details?: string;
}

/** `{type:"result"}`: the end of a turn. */
export interface CliResultEvent extends CliEventPayload {
  type: 'result';
  error?: CliResultError | null;
  modelUsage?: Record<string, { contextWindow?: number; maxOutputTokens?: number }> | null;
  model?: string | null;
}

/** `content_block` of a `content_block_start` stream event. */
export interface CliContentBlockStart {
  type: string;
  id?: string;
  name?: string;
  text?: string;
  thinking?: string;
  input?: Record<string, unknown>;
}

/** `delta` of a `content_block_delta` stream event. */
export interface CliStreamDelta {
  type?: string;
  text?: string;
  thinking?: string;
  partial_json?: unknown;
  [key: string]: unknown;
}

/** The raw API stream event inside `{type:"stream_event", event}`. */
export interface CliStreamInnerEvent {
  type?: string;
  index?: number;
  message?: { id?: string };
  content_block?: CliContentBlockStart;
  delta?: CliStreamDelta;
  [key: string]: unknown;
}

/** `{type:"stream_event"}` (`--include-partial-messages`). */
export interface CliStreamEvent extends CliEventPayload {
  type: 'stream_event';
  event?: CliStreamInnerEvent;
}
