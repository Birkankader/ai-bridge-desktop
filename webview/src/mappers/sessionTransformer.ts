import { parseUserContent } from '../pages/ChatPage/message-renderers/utils/parseUserContent';

/**
 * Convert a title for display
 * Strips system prompt tags, then truncates to 50 characters
 */
export const toTitle = (v?: string): string => {
  if (!v) return 'No title';
  const { text } = parseUserContent(v);
  return text.substring(0, 50) || 'No title';
}
