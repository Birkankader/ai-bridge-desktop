import { useTranslation } from '@/i18n';

/** The events a command hook can run at, in the order of the agent's work. */
export const HOOK_EVENTS = ['SessionStart', 'UserPromptSubmit', 'PreToolUse', 'PostToolUse', 'Stop', 'SubagentStop'] as const;

const NAME = /^[\w.*-]+$/;

/**
 * The tools a matcher names when it is a plain list (`a|b`, `^(a|b)$`, `mcp__.*`), so it can be read
 * as one; an empty list for every tool (`*`, nothing); null for any other expression, shown as written.
 */
export function matcherTools(matcher: string | null | undefined): string[] | null {
  const text = matcher?.trim() ?? '';
  if (text === '' || text === '*') return [];
  const inner = /^\^?\((.*)\)\$?$/.exec(text)?.[1] ?? text.replace(/^\^/, '').replace(/\$$/, '');
  const names = inner.split('|');
  return names.every(name => NAME.test(name)) ? names : null;
}

/** An event as the reader would say it. */
export function useHookEventName() {
  const { t } = useTranslation('settings');
  return (event: string) => t(`hooks.events.${event}`, { defaultValue: event });
}

/** The event in words, in the colour around it, the file's own name in the tooltip. */
export function HookEvent({ event }: { event: string }) {
  const eventName = useHookEventName();
  return <span title={event}>{eventName(event)}</span>;
}

/** The tools a hook looks at: a list when the matcher is one, else the matcher as written; nothing for every tool. */
export function HookTools({ matcher, tools, inline = false }: {
  /** As the file spells it. */
  matcher?: string | null;
  /** Already a list (the app's own hooks). */
  tools?: string[];
  /** After the event on its line rather than under it. */
  inline?: boolean;
}) {
  const listed = tools ?? matcherTools(matcher);
  const which = listed === null ? matcher : listed.join(', ');
  if (!which) return null;
  return inline
    ? <> · <span dir="ltr" className="break-words font-mono">{which}</span></>
    : <span dir="ltr" className="block break-words font-mono text-caption text-text-tertiary">{which}</span>;
}

/** A command a hook runs, as a code chip. */
export function HookCommand({ command }: { command: string }) {
  return <code dir="ltr"
    className="break-all rounded-md bg-surface-sunken px-1.5 py-px font-mono text-caption text-text-secondary">{command}</code>;
}
