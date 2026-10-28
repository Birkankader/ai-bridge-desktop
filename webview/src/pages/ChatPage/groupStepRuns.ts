import { LoadedMessageType } from '@/dto/common';
import { ContentBlockType, type ToolUseBlockDto } from '@/dto/message/ContentBlockDto';
import { isContentBlockArray, type LoadedMessageDto } from '@/types';
import { isStepTool } from './message-renderers/stepSummary';

export type BodyItem =
  | { kind: 'message'; message: LoadedMessageDto }
  /** A run of consecutive messages that are nothing but tool steps, drawn as one card. */
  | { kind: 'steps'; messages: LoadedMessageDto[]; stepCount: number };

/**
 * True when an assistant entry is nothing but compact tool steps (no prose, no
 * thinking, no failure notice), so it can share a card with its neighbours.
 */
export function isStepOnlyMessage(message: LoadedMessageDto): boolean {
  if (message.type !== LoadedMessageType.Assistant || message.isApiErrorMessage) return false;
  const content = message.message?.content;
  if (!isContentBlockArray(content)) return false;
  return content.every(
    block => block.type === ContentBlockType.ToolUse && isStepTool((block as ToolUseBlockDto).name),
  );
}

function stepsIn(message: LoadedMessageDto): number {
  const content = message.message?.content;
  return isContentBlockArray(content) ? content.length : 0;
}

/**
 * Folds a send's reply into rows and step cards: each maximal run of
 * step-only messages becomes one `steps` item, everything else stays a row.
 * Order is untouched, and no message is dropped or edited.
 */
export function groupStepRuns(messages: readonly LoadedMessageDto[]): BodyItem[] {
  const items: BodyItem[] = [];
  for (const message of messages) {
    if (isStepOnlyMessage(message)) {
      const last = items[items.length - 1];
      if (last?.kind === 'steps') {
        last.messages.push(message);
        last.stepCount += stepsIn(message);
      } else {
        items.push({ kind: 'steps', messages: [message], stepCount: stepsIn(message) });
      }
    } else {
      items.push({ kind: 'message', message });
    }
  }
  return items;
}
