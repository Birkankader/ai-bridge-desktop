import type { MessageType } from '@/shared';

export const MAX_KEY = 64;

export const FOCUS = 'focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus';
export const field = 'w-full rounded-lg border border-border-default bg-transparent px-2.5 py-1.5 text-sm text-text-primary focus:border-border-focus focus:outline-none';
export const button = `inline-flex items-center gap-1.5 rounded-lg border border-border-default bg-surface-overlay px-3 py-1.5 text-sm text-text-primary transition-colors hover:bg-surface-hover disabled:opacity-50 ${FOCUS}`;
export const quietButton = `rounded-lg px-3 py-1.5 text-sm text-text-secondary transition-colors hover:bg-surface-hover disabled:opacity-50 ${FOCUS}`;
export const iconButton = `shrink-0 rounded-md p-1.5 text-text-tertiary transition-colors hover:bg-surface-hover hover:text-state-error-fg disabled:opacity-50 ${FOCUS}`;
export const keyChip = 'min-w-0 break-all rounded-md bg-surface-hover px-1.5 py-0.5 font-mono text-xs text-text-primary';
/** A text that reads as text until it is pointed at or edited, and grows with what it holds. */
export const inlineText = '-mx-2 mt-1 block max-h-40 w-[calc(100%+1rem)] resize-none overflow-y-auto rounded-lg border border-transparent bg-transparent px-2 py-1 text-sm leading-relaxed text-text-primary [field-sizing:content] hover:border-border-default focus:border-border-focus focus:outline-none';
export const heading = 'm-0 text-sm font-medium text-text-primary';

/** Send one change of memory; resolves to whether the core took it. The panel shows a refusal. */
export type RunMemory = (type: MessageType, payload: Record<string, unknown>) => Promise<boolean>;

/** A date as the language writes it, or nothing when there is none to show. */
export function shortDate(when: string | null | undefined, language: string | undefined): string {
  if (!when) return '';
  const date = new Date(when);
  if (Number.isNaN(date.getTime())) return '';
  try {
    return new Intl.DateTimeFormat(language, { dateStyle: 'medium' }).format(date);
  } catch {
    return date.toLocaleDateString();
  }
}
