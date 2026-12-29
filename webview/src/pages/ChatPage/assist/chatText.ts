import { getTextContent, LoadedMessageType, type LoadedMessageDto } from '@/types';

/** What of a chat goes to the model: its first messages, for what it is about, and its latest ones. */
const FIRST = 2;
const MAX_EACH = 3000;
const MAX_ALL = 20_000;

/** The words of a chat as the page shows them, without its tools; empty while there are none. */
export function chatText(messages: readonly LoadedMessageDto[]): string {
  const said = messages.flatMap((message) => {
    const who = message.type === LoadedMessageType.User ? 'User' : message.type === LoadedMessageType.Assistant ? 'Agent' : null;
    const text = who ? getTextContent(message).trim() : '';
    return text ? [`${who}: ${text.length > MAX_EACH ? `${text.slice(0, MAX_EACH)} […]` : text}`] : [];
  });
  const first = said.slice(0, FIRST);
  let left = MAX_ALL - first.join('').length;
  const latest: string[] = [];
  for (let i = said.length - 1; i >= FIRST && left > said[i].length; i -= 1) {
    latest.unshift(said[i]);
    left -= said[i].length;
  }
  const missing = said.length > first.length + latest.length ? ['[…]'] : [];
  return [...first, ...missing, ...latest].join('\n\n');
}

/** When something was last said in a chat, in milliseconds; null when no message tells. */
export function lastSaidAt(messages: readonly LoadedMessageDto[]): number | null {
  for (let i = messages.length - 1; i >= 0; i -= 1) {
    const at = Date.parse(messages[i].timestamp ?? '');
    if (Number.isFinite(at)) return at;
  }
  return null;
}
