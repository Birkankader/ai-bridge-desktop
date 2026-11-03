/** How much of a running command's output a card holds. The whole output is in the saved file. */
export const LIVE_OUTPUT_LIMIT = 64 * 1024;

/** Keep the end of `text`, starting on a whole line when one starts close enough, on a whole character otherwise. */
function tailOf(text: string, limit: number): string {
  let start = text.length - limit;
  const line = text.indexOf('\n', start);
  if (line >= 0 && line - start < 1024) start = line + 1;
  else if ((text.charCodeAt(start) & 0xfc00) === 0xdc00) start += 1;
  return text.slice(start);
}

/** The card's text after one more frame: output in the order it came, its end if it is too long. */
export function appendLiveOutput(
  current: string | undefined,
  text: string,
  skippedNote: string | null,
  limit = LIVE_OUTPUT_LIMIT,
): string {
  const before = current ?? '';
  const gap = skippedNote === null ? '' : `${before === '' || before.endsWith('\n') ? '' : '\n'}${skippedNote}\n`;
  const next = `${before}${gap}${text}`;
  return next.length > limit ? tailOf(next, limit) : next;
}

// eslint-disable-next-line no-control-regex -- terminal escape sequences are what this removes
const TERMINAL_ESCAPE = /\x1b(?:\[[0-?]*[ -/]*[@-~]?|\][^\x07\x1b]*(?:\x07|\x1b\\)?|[PX^_][^\x1b]*(?:\x1b\\)?|[ -/]*[0-~]?)/g;

/**
 * Output as a terminal would leave it. The core strips colours and overwritten progress lines from
 * what it reads back, but frames arrive in pieces and an older journal holds a command's bytes as they
 * were, so a card cleans what it draws. The record itself is left alone.
 */
export function terminalText(text: string): string {
  const plain = text.includes('\x1b') ? text.replace(TERMINAL_ESCAPE, '') : text;
  if (!plain.includes('\r')) return plain;
  return plain
    .split('\n')
    .map((line) => {
      const whole = line.replace(/\r+$/, '');
      return whole.slice(whole.lastIndexOf('\r') + 1);
    })
    .join('\n');
}
