import { classifyApiFailure } from '@/shared';
import { LoadedMessageDto, getTextContent, isAuthErrorMessage, isContentBlockArray, isLimitErrorMessage } from '../../types';
import { LoadedMessageType } from '../../dto/common';
import { ContentBlockType } from '../../dto/message/ContentBlockDto';
import { isAutoContinueMessage } from './message-renderers/utils/autoContinue';

/** A synthetic API-error entry for a failure automatic recovery retries. */
export function isTransientApiError(message: LoadedMessageDto): boolean {
  if (message.type !== LoadedMessageType.Assistant || !message.isApiErrorMessage) return false;
  if (isAuthErrorMessage(message) || isLimitErrorMessage(message)) return false;
  const content = message.message?.content;
  if (isContentBlockArray(content) && content.some(block => block.type !== ContentBlockType.Text)) return false;
  const kind = classifyApiFailure(getTextContent(message), message.error, message.apiErrorStatus);
  return kind === 'network' || kind === 'server' || kind === 'rate';
}

/**
 * Fold a run of failed automatic retries into its last error entry.
 *
 * While the network is down every attempt adds an error entry and a resume
 * notice that produced nothing, and eight attempts stacked that way fill the
 * panel. Only attempts with nothing between them are folded — an attempt that
 * streamed part of a reply stays in full — and the remaining entry carries the
 * number of attempts it stands for (`apiRetryCount`). Display only: the
 * transcript and the message list keep every entry.
 */
export function foldApiRetries(messages: LoadedMessageDto[]): LoadedMessageDto[] {
  let folded: LoadedMessageDto[] | null = null;
  let carried = 0;
  for (let i = 0; i < messages.length; i++) {
    const message = messages[i];
    const failedAgain = isTransientApiError(message)
      && i + 2 < messages.length
      && isAutoContinueMessage(messages[i + 1])
      && isTransientApiError(messages[i + 2]);
    if (failedAgain) {
      folded ??= messages.slice(0, i);
      carried += message.apiRetryCount ?? 1;
      i++; // the resume notice of an attempt that failed again
      continue;
    }
    if (carried > 0) {
      folded!.push({ ...message, apiRetryCount: carried + (message.apiRetryCount ?? 1) });
      carried = 0;
      continue;
    }
    folded?.push(message);
  }
  return folded ?? messages;
}
