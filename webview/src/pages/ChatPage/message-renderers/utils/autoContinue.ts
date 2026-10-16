import { AUTO_CONTINUE_PROMPTS, isAutoContinuePrompt } from '@/shared';
import { getTextContent, type LoadedMessageDto } from '../../../../types';
import { LoadedMessageType } from '../../../../dto/common';
import { parseUserContent } from './parseUserContent';

/**
 * A `user` entry that resumed a reply a temporary API failure interrupted —
 * sent by automatic recovery or by the error banner's resume action — rather
 * than something the user typed.
 *
 * Recognized by its exact text, which is all a reloaded transcript keeps. The
 * banner's resume goes through the ordinary send path, which may prepend the
 * IDE-context tags, so those are stripped before comparing.
 */
export function isAutoContinueMessage(message: LoadedMessageDto): boolean {
  if (message.type !== LoadedMessageType.User) return false;
  const text = getTextContent(message);
  if (isAutoContinuePrompt(text)) return true;
  return AUTO_CONTINUE_PROMPTS.some(prompt => text.includes(prompt))
    && isAutoContinuePrompt(parseUserContent(text).text);
}
