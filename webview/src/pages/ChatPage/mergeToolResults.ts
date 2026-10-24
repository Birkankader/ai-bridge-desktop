import { LoadedMessageDto, isContentBlockArray, getTextContent } from '../../types';
import { ToolUseBlockDto, ToolResultBlockDto, ContentBlockType } from '../../dto/message/ContentBlockDto';
import { transformContentBlocks } from '../../mappers/contentBlockTransformer';
import type { SubAgentMessage } from '../../dto/message/ContentBlockDto';
import { LoadedMessageType, MessageRole } from '../../dto/common';
import { parseWorkflowNotification, hasWorkflowNotification } from './message-renderers/utils/parseWorkflowNotification';

interface CachedToolUse {
  source: ToolUseBlockDto;
  block: ToolUseBlockDto;
  progressEntries?: LoadedMessageDto[];
  workflowSource?: LoadedMessageDto;
}

interface MergeCache {
  toolUses: Map<string, CachedToolUse>;
  messages: Map<LoadedMessageDto, LoadedMessageDto>;
  sources?: LoadedMessageDto[];
  rendered?: LoadedMessageDto[];
  renderedIndices?: number[];
}

function sameEntries<T>(left: T[] | undefined, right: T[] | undefined): boolean {
  return left === right || (!!left && !!right && left.length === right.length
    && left.every((entry, index) => entry === right[index]));
}

/**
 * A transcript-local merger. Reuse unchanged tool messages so React.memo can
 * skip their expensive renderers during streaming. Only the current input is
 * retained; paging/session changes replace the cache rather than growing it.
 */
export function createToolResultMerger(): typeof mergeToolResults {
  const cache: MergeCache = { toolUses: new Map(), messages: new Map() };
  return messages => mergeAssistantUpdate(messages, cache) ?? merge(messages, cache);
}

/**
 * A text/thinking delta changes one assistant but none of its tool attachments.
 * Check source identities once, then refresh only that assistant's projection.
 * Tool input changes, progress/results, paging and multiple changed sources use
 * the full merge below. The private source snapshot also detects array entries
 * replaced in place without retaining every earlier streaming generation.
 */
function mergeAssistantUpdate(messages: LoadedMessageDto[], cache: MergeCache): LoadedMessageDto[] | undefined {
  const { sources, rendered, renderedIndices } = cache;
  if (!sources || !rendered || !renderedIndices || sources.length !== messages.length) return;
  let changed = -1;
  for (let index = 0; index < messages.length; index++) {
    if (sources[index] === messages[index]) continue;
    if (changed !== -1) return;
    changed = index;
  }
  if (changed === -1) return rendered;

  const previous = sources[changed];
  const next = messages[changed];
  if (previous.type !== LoadedMessageType.Assistant || next.type !== LoadedMessageType.Assistant) return;
  // Keep this path limited to a standalone assistant with stable identity.
  // Linked/sub-agent entries and identity changes use the attachment pass.
  if (previous.uuid !== next.uuid || previous.sourceToolUseID || next.sourceToolUseID
    || previous.parentToolUseID || next.parentToolUseID) return;
  const previousContent = previous.message?.content;
  const content = next.message?.content;
  const previousTools = isContentBlockArray(previousContent)
    ? previousContent.filter(block => block.type === ContentBlockType.ToolUse) : [];
  const tools = isContentBlockArray(content)
    ? content.filter(block => block.type === ContentBlockType.ToolUse) : [];
  if (!sameEntries(previousTools, tools)) return;

  const projected = tools.length && isContentBlockArray(content)
    ? { ...next, message: { ...next.message!, content: content.map(block =>
      block.type === ContentBlockType.ToolUse
        ? (cache.toolUses.get((block as ToolUseBlockDto).id)?.block ?? block)
        : block,
    ) } }
    : next;
  const result = rendered.slice();
  result[renderedIndices[changed]] = projected;
  sources[changed] = next;
  cache.messages.delete(previous);
  if (tools.length) cache.messages.set(next, projected);
  cache.rendered = result;
  return result;
}

/**
 * Convert progress entries into SubAgentMessage array.
 * Filters to only `agent_progress` type (excludes `hook_progress` and others).
 * Both assistant (tool_use) and user (tool_result) roles are preserved;
 * merging of tool_result into tool_use happens in TaskRenderer.
 */
export function buildSubAgentMessages(progressEntries: LoadedMessageDto[]): SubAgentMessage[] {
  return progressEntries
    .filter(entry => entry.data?.type === 'agent_progress' && entry.data?.message)
    .map(entry => {
      const msgData = entry.data!.message.message;
      const content = transformContentBlocks(msgData.content);
      return {
        content,
        role: msgData.role as MessageRole,
        timestamp: entry.timestamp ?? '',
      };
    })
    .sort((a, b) => {
      return new Date(a.timestamp).getTime() - new Date(b.timestamp).getTime();
    });
}

/**
 * Merge tool_result user messages into the preceding assistant's tool_use blocks,
 * attach sub-agent progress (Task) and child messages (Skill), and hide the
 * now-merged user messages from the rendered list.
 *
 * Returns a new array; the input messages and their nested blocks are never mutated.
 */
export function mergeToolResults(messages: LoadedMessageDto[]): LoadedMessageDto[] {
  return merge(messages);
}

function merge(messages: LoadedMessageDto[], cache?: MergeCache): LoadedMessageDto[] {
  // Phase 0: Collect progress entries grouped by parentToolUseID
  const progressMap = new Map<string, LoadedMessageDto[]>();
  for (const msg of messages) {
    if (msg.type === LoadedMessageType.Progress && msg.parentToolUseID) {
      const list = progressMap.get(msg.parentToolUseID) || [];
      list.push(msg);
      progressMap.set(msg.parentToolUseID, list);
    }
  }

  // Build tool_use_id → cloned ToolUseBlockDto lookup from all assistant messages.
  // Cloning prevents mutation of the original block objects (which live on the
  // shared messages array). In-place mutation would break React.memo bailouts on
  // MessageBubble — referential equality holds, but the cloned inner block would
  // be wrong — and could also duplicate runtime fields on re-render
  // (e.g. React StrictMode).
  const toolUseMap = new Map<string, ToolUseBlockDto>();
  const nextToolUses = new Map<string, CachedToolUse>();
  for (const msg of messages) {
    if (msg.type !== LoadedMessageType.Assistant) continue;
    const content = msg.message?.content;
    if (!isContentBlockArray(content)) continue;
    for (const block of content) {
      if (block.type === ContentBlockType.ToolUse) {
        const orig = block as ToolUseBlockDto;
        const clone = {
          ...orig,
          tool_result: undefined,
          childMessages: undefined,
          subAgentMessages: undefined,
          workflowNotification: undefined,
        };
        toolUseMap.set(orig.id, clone);
        nextToolUses.set(orig.id, { source: orig, block: clone });
      }
    }
  }

  // Phase 1.5: Attach progress entries to Task tool_use blocks
  for (const [parentId, progressEntries] of progressMap) {
    const toolUseBlock = toolUseMap.get(parentId);
    if (toolUseBlock) {
      const previous = cache?.toolUses.get(parentId);
      toolUseBlock.subAgentMessages = previous && sameEntries(previous.progressEntries, progressEntries)
        ? previous.block.subAgentMessages
        : buildSubAgentMessages(progressEntries);
      nextToolUses.get(parentId)!.progressEntries = progressEntries;
    }
  }

  // Phase 2: Attach tool_result / child messages to the tool_use clones and
  // record which user messages are now merged (and must be hidden). Tracked by
  // object reference since uuid is optional.
  const mergedUserMsgs = new Set<LoadedMessageDto>();
  for (const msg of messages) {
    if (msg.type !== LoadedMessageType.User) continue;

    // Phase 2-pre: Attach a dynamic-workflow <task-notification> to its Workflow
    // tool_use (matched by <tool-use-id>) and hide the raw XML user bubble. Only
    // hidden when the target tool_use is present in this chain — otherwise the
    // message falls through and stays visible rather than vanishing silently.
    const text = getTextContent(msg);
    if (text && hasWorkflowNotification(text)) {
      const notification = parseWorkflowNotification(text);
      const toolUseBlock = notification?.toolUseId
        ? toolUseMap.get(notification.toolUseId)
        : undefined;
      if (notification && toolUseBlock) {
        toolUseBlock.workflowNotification = notification;
        nextToolUses.get(notification.toolUseId!)!.workflowSource = msg;
        mergedUserMsgs.add(msg);
        continue;
      }
    }

    // Phase 2a: Attach child messages linked via sourceToolUseID (e.g. skill-expanded prompts)
    if (msg.sourceToolUseID) {
      const toolUseBlock = toolUseMap.get(msg.sourceToolUseID);
      if (toolUseBlock) {
        if (!toolUseBlock.childMessages) toolUseBlock.childMessages = [];
        toolUseBlock.childMessages.push(msg);
        mergedUserMsgs.add(msg);
        continue; // Rendered inside the tool renderer
      }
    }

    // Phase 2b: Attach tool_result messages
    const content = msg.message?.content;
    if (isContentBlockArray(content)) {
      const isToolResultOnly = content.every(block => block.type === ContentBlockType.ToolResult);
      if (isToolResultOnly) {
        let attached = false;
        for (const block of content) {
          if (block.type === ContentBlockType.ToolResult) {
            const toolUseBlock = toolUseMap.get((block as ToolResultBlockDto).tool_use_id);
            if (toolUseBlock) {
              toolUseBlock.tool_result = msg;
              attached = true;
            }
          }
        }
        // Only hide the user message once its result is attached to a loaded
        // tool_use. When paging splits the pair — the tool_use sits on an
        // older, not-yet-loaded page — leave it visible rather than dropping
        // the tool output silently (mirrors the workflow-notification path above).
        if (attached) mergedUserMsgs.add(msg);
      }
    }
  }

  // Attachments are immutable source entries. Compare their identities rather
  // than serializing the full transcript, and reuse only a matching source
  // block so input deltas and other original fields always invalidate it.
  for (const [id, next] of nextToolUses) {
    const previous = cache?.toolUses.get(id);
    if (previous && previous.source === next.source
      && previous.block.tool_result === next.block.tool_result
      && sameEntries(previous.block.childMessages, next.block.childMessages)
      && previous.block.subAgentMessages === next.block.subAgentMessages
      && previous.workflowSource === next.workflowSource) {
      next.block = previous.block;
      toolUseMap.set(id, previous.block);
    }
  }

  // Phase 3: Build the rendered list. Progress entries and merged tool_result
  // user messages are hidden. Assistant messages that contain tool_use blocks
  // are rebuilt as NEW objects whose blocks point at the merged clones — this is
  // what surfaces the tool_result (OUT), sub-agent progress and child messages
  // in the UI. Messages without tool_use keep their original reference so
  // MessageBubble's React.memo bailout still holds.
  const result: LoadedMessageDto[] = [];
  const nextMessages = new Map<LoadedMessageDto, LoadedMessageDto>();
  const renderedIndices = cache ? new Array<number>(messages.length).fill(-1) : undefined;
  for (let index = 0; index < messages.length; index++) {
    const msg = messages[index];
    if (msg.type === LoadedMessageType.Progress) continue;
    if (msg.type === LoadedMessageType.User && mergedUserMsgs.has(msg)) continue;
    if (renderedIndices) renderedIndices[index] = result.length;

    if (msg.type === LoadedMessageType.Assistant) {
      const message = msg.message;
      const content = message?.content;
      if (message && isContentBlockArray(content) && content.some(b => b.type === ContentBlockType.ToolUse)) {
        const newContent = content.map(block =>
          block.type === ContentBlockType.ToolUse
            ? (toolUseMap.get((block as ToolUseBlockDto).id) ?? block)
            : block,
        );
        const previous = cache?.messages.get(msg);
        const previousContent = previous?.message?.content;
        const merged = previous && isContentBlockArray(previousContent) && sameEntries(previousContent, newContent)
          ? previous
          : { ...msg, message: { ...message, content: newContent } };
        result.push(merged);
        nextMessages.set(msg, merged);
        continue;
      }
    }
    result.push(msg);
  }
  if (cache) {
    cache.toolUses = nextToolUses;
    cache.messages = nextMessages;
    cache.sources = messages.slice();
    cache.rendered = result;
    cache.renderedIndices = renderedIndices;
  }
  return result;
}
