import { findMentionAtCaret } from './mentionToken';

/**
 * True when the caret sits inside an `@mention` token — i.e. the user is
 * currently picking a file rather than typing the command itself.
 *
 * The slash command panel and the mention dropdown occupy the same slot above
 * the composer, so only one may render at a time. Deciding by "does the input
 * start with `/`" alone kept the slash panel pinned open for the whole line,
 * which hid the mention dropdown for every `/command @file` input (issue #236).
 * Asking where the caret is instead lets both features share the slot: the
 * mention wins while the caret is in its token, the command panel wins
 * everywhere else.
 *
 * The trigger rules are {@link findMentionAtCaret}'s, the same ones
 * `useMention.detectMention` applies: an `@` must start a line or follow a space,
 * and a whitespace character ends the query, except after `@"` where the query
 * runs to the closing quote. A mention the dropdown would not offer must not
 * displace the command panel either.
 */
export function isCaretInMentionToken(value: string, caretPosition: number): boolean {
  return findMentionAtCaret(value, caretPosition) !== null;
}
