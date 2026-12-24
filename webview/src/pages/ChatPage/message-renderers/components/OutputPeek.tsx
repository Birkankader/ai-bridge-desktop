import { useMemo } from 'react';
import { terminalText } from '@/hooks/chatStream/liveOutput';
import { useTranslation } from '@/i18n';

const PEEK_LINES = 3;
/** Only the end is read, so a build log of megabytes costs no more than a short answer. */
const PEEK_SOURCE_CHARS = 4_000;
const PEEK_LINE_CHARS = 240;

/** The last lines of a command's output that say something, and how many came before them. */
export function outputPeek(text: string): { lines: string[]; earlier: number } {
  const spoken = (part: string) => terminalText(part).split('\n').map(line => line.trimEnd()).filter(Boolean);
  const tail = spoken(text.slice(-PEEK_SOURCE_CHARS));
  const total = text.length > PEEK_SOURCE_CHARS
    ? text.split('\n').filter(line => line.trim()).length
    : tail.length;
  const lines = tail.slice(-PEEK_LINES).map(line => line.length > PEEK_LINE_CHARS ? `${line.slice(0, PEEK_LINE_CHARS)}…` : line);
  return { lines, earlier: Math.max(0, total - lines.length) };
}

/**
 * How a command ended, under its closed line: the last lines it printed. The line itself says only
 * what ran, and a reader following the work wants what came of it without opening every step. A click
 * opens the step, which holds the whole output; the step's own line is that button for the keyboard
 * and a screen reader, so this one is for the eye alone.
 */
export function OutputPeek({ text, onOpen }: { text: string; onOpen: () => void }) {
  const { t } = useTranslation('chatTools');
  const { lines, earlier } = useMemo(() => outputPeek(text), [text]);
  if (lines.length === 0) return null;
  return (
    <button
      type="button"
      tabIndex={-1}
      aria-hidden="true"
      data-output-peek
      onClick={onOpen}
      className="block w-full cursor-pointer px-3 pb-2 ps-[2.375rem] text-start text-label text-text-secondary"
    >
      {earlier > 0 && <span className="block text-text-tertiary">{t('step.earlierLines', { count: earlier })}</span>}
      {lines.map((line, index) => (
        <span key={index} dir="ltr" className="block truncate font-mono">{line}</span>
      ))}
    </button>
  );
}
