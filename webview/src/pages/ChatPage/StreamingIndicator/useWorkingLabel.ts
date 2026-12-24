import { useMemo } from 'react';
import { useTranslation } from '@/i18n';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { LoadedMessageType } from '@/dto/common';
import { ContentBlockType, type ToolUseBlockDto } from '@/dto/message/ContentBlockDto';
import { isContentBlockArray, type LoadedMessageDto } from '@/types';
import { useAwaitingApprovalToolId } from '../message-renderers/ToolRenderers/common/awaitingApproval';
import { toolStatus } from '../message-renderers/ToolRenderers/common/toolStatus';
import { describeNativeToolStep, describeToolStep, type StepSummary } from '../message-renderers/stepSummary';

/** A command can be a paragraph; the line under the chat names it, the step's own row shows it. */
const MAX_TARGET_CHARS = 72;

/** What the agent is doing now, read from the end of the reply. */
export type Working =
  | { kind: 'step'; step: StepSummary }
  | { kind: 'steps'; count: number }
  | { kind: 'writing' }
  | null;

function isWriting(message: LoadedMessageDto | undefined): boolean {
  if (!message?.isStreaming || message.type !== LoadedMessageType.Assistant || message.nativeTool) return false;
  const content = message.message?.content;
  if (typeof content === 'string') return content.trim() !== '';
  const last = isContentBlockArray(content) ? content[content.length - 1] : undefined;
  return last?.type === ContentBlockType.Text && last.text.trim() !== '';
}

/**
 * The calls of the reply in progress that have not answered yet. A call a permission card waits on
 * has not started, so it is not one of them, and the plan's own call draws no row to name.
 */
export function currentWork(messages: readonly LoadedMessageDto[], waitingToolId: string | null, workingDirectory: string | null): Working {
  const running: (() => StepSummary)[] = [];
  for (let at = messages.length - 1; at >= 0; at -= 1) {
    const message = messages[at];
    if (message.type === LoadedMessageType.User) break;
    if (message.type !== LoadedMessageType.Assistant) continue;
    const tool = message.nativeTool;
    if (tool) {
      if (tool.status === 'running' && tool.name !== 'update_plan' && tool.toolCallId !== waitingToolId) {
        running.push(() => describeNativeToolStep({ tool, workingDirectory }));
      }
      continue;
    }
    const content = message.message?.content;
    if (!isContentBlockArray(content)) continue;
    for (const block of content) {
      if (block.type !== ContentBlockType.ToolUse) continue;
      const toolUse = block as ToolUseBlockDto & { tool_result?: LoadedMessageDto };
      const status = toolStatus(toolUse.tool_result, message.isStreaming ?? false);
      if (status === 'progress' && toolUse.id !== waitingToolId) {
        running.push(() => describeToolStep({ toolUse, status, workingDirectory }));
      }
    }
  }
  if (running.length > 1) return { kind: 'steps', count: running.length };
  if (running.length === 1) return { kind: 'step', step: running[0]() };
  return isWriting(messages[messages.length - 1]) ? { kind: 'writing' } : null;
}

/**
 * The words of the line under a reply in progress: the step that runs, how many when several do, or
 * that the answer is being written. Undefined leaves the line's own word, thinking.
 */
export function useWorkingLabel(messages: readonly LoadedMessageDto[], active: boolean): string | undefined {
  const { t } = useTranslation('chat');
  const { t: tt } = useTranslation('chatTools');
  const waitingToolId = useAwaitingApprovalToolId();
  const workingDirectory = useWorkingDirOrNull()?.workingDirectory ?? null;
  return useMemo(() => {
    const work = active ? currentWork(messages, waitingToolId, workingDirectory) : null;
    switch (work?.kind) {
      case 'step': {
        const { sentence, target } = work.step;
        const name = target.length > MAX_TARGET_CHARS ? `${target.slice(0, MAX_TARGET_CHARS)}…` : target;
        // The line ends with its own ellipsis.
        return tt(`step.sentence.${sentence}`, { target: name }).trim().replace(/…$/, '');
      }
      case 'steps': return t('streamingIndicator.steps', { count: work.count });
      case 'writing': return t('streamingIndicator.writing');
      default: return undefined;
    }
  }, [messages, active, waitingToolId, workingDirectory, t, tt]);
}
