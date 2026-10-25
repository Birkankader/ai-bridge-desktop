import { LoadedMessageType } from '@/dto/common';
import { MessageDto, type LoadedMessageDto } from '@/types';
import type { CliApiMessage, CliUserEvent } from '@/types/cli-events';
import { generateMessageId, rendersAsOwnBubble } from '../messageList';
import { sealStreamingAssistant } from '../resets';
import { appendMessage, type ChatStreamRuntime } from '../runtime';
import { toAgentProgressEntry } from './progressEvent';

/**
 * The CLI's `message` object as the DTO the renderers read.
 *
 * Both describe the same JSON: the CLI writes `role` as a plain string and
 * `content` as unparsed blocks, while the DTO types them as `MessageRole` and
 * content-block objects. Copying the fields onto a `MessageDto` keeps every
 * field the CLI sent (original-data rule) instead of restating the mismatch as
 * an assertion; the values are unchanged either way, because streaming never
 * runs the class-transformer decorators.
 */
function toMessageDto(apiMessage: CliApiMessage): MessageDto {
  return Object.assign(new MessageDto(), apiMessage);
}

/** ── user (NEW — user message sent from another tab/source) ── */
export function handleUserEvent(rt: ChatStreamRuntime, cliEvent: CliUserEvent): void {
  const { lastSkillToolUseIdRef } = rt.refs;
  // CLI replay is a consumption acknowledgement. Backend admission owns
  // the visible prompt, so this must not create a duplicate user bubble.
  if (cliEvent.isReplay === true) return;
  // Sub-agent user events → convert to progress (same shape as history load)
  const parentToolUseId = cliEvent.parent_tool_use_id;
  if (parentToolUseId) {
    appendMessage(rt, toAgentProgressEntry(cliEvent, parentToolUseId));
    return;
  }

  const userMsg = cliEvent.message;
  if (!userMsg) return;

  // Derive sourceToolUseID for isSynthetic skill-expanded prompts.
  // CLI streaming doesn't include sourceToolUseID, but sends events in order:
  //   1. user (tool_result for Skill, with tool_use_result.commandName)
  //   2. user (isSynthetic=true, the expanded skill prompt)
  // We track the tool_use_id from step 1 and apply it in step 2.
  let sourceToolUseID = cliEvent.sourceToolUseID;

  const toolUseResult = cliEvent.tool_use_result;
  const commandName = typeof toolUseResult === 'object' && toolUseResult !== null
    ? (toolUseResult as { commandName?: unknown }).commandName
    : undefined;
  const msgContent = userMsg.content;
  if (commandName && Array.isArray(msgContent)) {
    // Step 1: tool_result for a Skill call — remember its tool_use_id
    const toolResultBlock = (msgContent as Array<Record<string, unknown>>).find(b => b.type === 'tool_result');
    if (toolResultBlock?.tool_use_id) {
      lastSkillToolUseIdRef.current = toolResultBlock.tool_use_id as string;
    }
  } else if (cliEvent.isSynthetic && lastSkillToolUseIdRef.current) {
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
  const cliTimestamp = cliEvent.timestamp;
  const userMessage: LoadedMessageDto = {
    type: LoadedMessageType.User,
    uuid: cliEvent.uuid || generateMessageId(),
    timestamp: cliTimestamp ?? new Date().toISOString(),
    message: toMessageDto(userMsg),
    sourceToolUseID,
    isSynthetic: cliEvent.isSynthetic === true ? true : undefined,
    isCompactSummary: cliEvent.isCompactSummary === true ? true : undefined,
    isVisibleInTranscriptOnly: cliEvent.isVisibleInTranscriptOnly === true ? true : undefined,
    origin: cliEvent.origin,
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
  appendMessage(rt, userMessage, !cliTimestamp);

  // A CLI entry that renders as its own bubble mid-turn needs the open
  // assistant message closed off, or every following delta pushes it
  // down the screen (#211). Tool results and skill prompts are folded
  // into the tool call above by mergeToolResults, so they never occupy
  // a row of their own and must not split the bubble.
  if (rendersAsOwnBubble(userMessage)) {
    sealStreamingAssistant(rt);
  }
}
