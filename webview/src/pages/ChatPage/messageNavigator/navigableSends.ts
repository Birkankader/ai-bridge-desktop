import { getTextContent, isContentBlockArray, type LoadedMessageDto } from '@/types';
import { ContentBlockType } from '@/dto/message/ContentBlockDto';
import { isUserSend } from '../paging';
import { parseUserContent } from '../message-renderers/utils/parseUserContent';
import { hasVisibleGlyph } from '../message-renderers/components/IfVisible';

/** One dot in the message navigator: a send the user can see as their own bubble. */
export interface NavigableSend {
  uuid: string;
  /** Single-line text for the dot's tooltip; empty for an image-only send. */
  preview: string;
}

const INTERRUPTED = new Set(['[Request interrupted by user]', '[Request interrupted by user for tool use]']);
const PREVIEW_LENGTH = 120;

/**
 * The user's own sends, in transcript order, as the navigator shows them.
 *
 * `isUserSend` already drops tool results and CLI-authored entries. What is left
 * still includes entries `UserMessageRenderer` draws as something other than the
 * user's bubble — an interruption marker, a model-change notice, an empty
 * caveat — and a dot for those would jump to a line the user never typed.
 */
export function navigableSends(messages: LoadedMessageDto[]): NavigableSend[] {
  const sends: NavigableSend[] = [];
  for (const message of messages) {
    if (!message.uuid || message.deliveryState === 'queued' || !isUserSend(message)) continue;
    if (message.origin?.kind === 'peer') continue;
    const parsed = parseUserContent(getTextContent(message));
    const text = parsed.text.trim();
    if (INTERRUPTED.has(text)) continue;
    if (parsed.hasLocalCommandStdout || parsed.commandName === 'model') continue;
    const command = hasVisibleGlyph(parsed.commandName) ? `/${parsed.commandName}` : '';
    const content = message.message?.content;
    const hasImage = !!message.nativeImages?.length
      || (isContentBlockArray(content) && content.some(block => block.type === ContentBlockType.Image));
    if (!command && !hasVisibleGlyph(text) && !hasImage) continue;
    const preview = [command, text].filter(Boolean).join(' ').replace(/\s+/g, ' ');
    sends.push({ uuid: message.uuid, preview: preview.length > PREVIEW_LENGTH ? `${preview.slice(0, PREVIEW_LENGTH - 1)}…` : preview });
  }
  return sends;
}
