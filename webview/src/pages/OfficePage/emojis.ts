/**
 * The emoji the office's chat offers, by kind. Only ones every system the app runs on draws: no flags,
 * which Windows shows as two letters.
 */
export const EMOJI_GROUPS: readonly { id: 'faces' | 'hands' | 'office' | 'food' | 'nature' | 'signs'; emojis: readonly string[] }[] = [
  { id: 'faces', emojis: [...'😀😄😁😂🤣😊😉😍🥰😘😎🤓🤩🥳😅😇🙂🙃😏😋😜🤔🤨😐😴🥱😮😳🥺😢😭😤😡🤯😱🥶🤒🤫🫠🤖👻'] },
  { id: 'hands', emojis: ['👍', '👎', '👌', '✌️', '🤞', '🤘', '👋', '👏', '🙌', '🙏', '💪', '🤝', '👊', '👀', '🫡', '🤷', '🤦', '🙋'] },
  { id: 'office', emojis: ['💻', '⌨️', '🖥️', '📎', '📌', '📅', '📈', '📉', '📝', '📞', '🔧', '🐛', '🚀', '🔥', '💡', '⏰', '🏆', '🎯', '🎉', '🎁', '🎵', '⚽', '🎮', '🏠'] },
  { id: 'food', emojis: ['☕', '🍵', '🥤', '🍺', '🥐', '🥯', '🍕', '🍔', '🌯', '🥗', '🍜', '🍰', '🍩', '🍪', '🍫', '🍎', '🍓', '🍉'] },
  { id: 'nature', emojis: ['🐈', '🐱', '🐈‍⬛', '🐶', '🐾', '🦆', '🦄', '🐧', '🌵', '🌻', '🌈', '☀️', '🌧️', '❄️', '⛄', '🎄', '🌙', '⭐'] },
  { id: 'signs', emojis: ['❤️', '🧡', '💛', '💚', '💙', '💜', '🖤', '💔', '✨', '💯', '✅', '❌', '⚠️', '❓', '❗', '💤', '💬', '➕'] },
];

/** How many emoji stand in a row of the picker. */
export const EMOJI_COLUMNS = 8;
/** The most recent ones kept: two rows. */
export const RECENT_EMOJIS = EMOJI_COLUMNS * 2;
const RECENT_KEY = 'aibridge:officeEmoji';
const KNOWN: ReadonlySet<string> = new Set(EMOJI_GROUPS.flatMap(group => group.emojis));

/** The emoji the user picked last on this computer, the newest first. */
export function recentEmojis(): string[] {
  try {
    const kept: unknown = JSON.parse(localStorage.getItem(RECENT_KEY) ?? '[]');
    if (!Array.isArray(kept)) return [];
    return [...new Set(kept.filter((emoji): emoji is string => typeof emoji === 'string' && KNOWN.has(emoji)))].slice(0, RECENT_EMOJIS);
  } catch {
    return [];
  }
}

/** Keeps one as the newest picked. */
export function rememberEmoji(emoji: string): void {
  try {
    localStorage.setItem(RECENT_KEY, JSON.stringify([emoji, ...recentEmojis().filter(kept => kept !== emoji)].slice(0, RECENT_EMOJIS)));
  } catch {
    // Without storage the picker only shows no recent ones.
  }
}

const EMOJI_ONLY = /^(?:\p{Extended_Pictographic}|\p{Emoji_Modifier}|\p{Regional_Indicator}|\u{fe0f}|\u{200d}|\s)+$/u;

/** Whether a line is a few emoji and nothing else, which is then shown large. */
export function isEmojiOnly(text: string): boolean {
  const line = text.trim();
  return line !== '' && [...line].length <= 16 && EMOJI_ONLY.test(line);
}

/** `text` with an emoji put in between two places of it, and where the caret stands after. */
export function insertEmoji(text: string, from: number, to: number, emoji: string): { text: string; caret: number } {
  return { text: text.slice(0, from) + emoji + text.slice(to), caret: from + emoji.length };
}
