import { createContext, useContext } from 'react';
import { ContentBlockType, type ToolUseBlockDto } from '@/dto/message/ContentBlockDto';
import { isContentBlockArray, type LoadedMessageDto } from '@/types';

/**
 * The tool call whose card is on screen at the end of the stream, waiting on the
 * user (the question Claude asked). The card is the one place that question is
 * drawn, so the call itself is withheld from the stream while it is open: a bare
 * "AskUserQuestion" line above the card says nothing the card does not say.
 *
 * The conversation page provides it; null (or no provider) means no card is open
 * and every call is drawn as usual. Once the question is answered the call has a
 * result, and it is drawn again with the question and the answer.
 */
export const PromptOwnedToolContext = createContext<string | null>(null);

export function usePromptOwnedToolId(): string | null {
  return useContext(PromptOwnedToolContext);
}

/** Whether [toolUse] is the unanswered call the open card belongs to. */
export function isOwnedByPromptCard(toolUse: Pick<ToolUseBlockDto, 'id' | 'tool_result'>, ownedId: string | null): boolean {
  return ownedId !== null && toolUse.id === ownedId && !toolUse.tool_result;
}

/**
 * Whether [message] holds nothing but that call, so nothing of it is left to draw
 * and the row (its time, its gutter label, its bookmark) should not be either.
 */
export function isOnlyOwnedByPromptCard(message: LoadedMessageDto, ownedId: string | null): boolean {
  if (ownedId === null) return false;
  const content = message.message?.content;
  if (!isContentBlockArray(content) || content.length === 0) return false;
  return content.every(
    (block) => block.type === ContentBlockType.ToolUse && isOwnedByPromptCard(block as ToolUseBlockDto, ownedId),
  );
}
