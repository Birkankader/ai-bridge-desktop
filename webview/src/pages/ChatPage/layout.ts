import { useAppShellOrNull } from '@/components/AppShell/AppShellContext';
import { useLedgerView } from '@/hooks/useLedgerView';

/** Shared by the fixed toolbar, transcript inset, banners and pinned-send observer. */
export const CHAT_HEADER_HEIGHT = 76;

/**
 * The header inside the app shell: one quiet row (session title and project),
 * since the rail already carries the session list, the project switcher and
 * the new-chat action the two-row toolbar used to hold.
 */
export const SHELL_HEADER_HEIGHT = 44;

/** The same row in the Ledger view, which sets its title larger (styles/ledger/surface.css). */
export const LEDGER_SHELL_HEADER_HEIGHT = 48;

/**
 * Height of the chat's top bar for the screen it is drawn in. The transcript
 * inset, the banners, the message navigator and the model picker all hang off
 * this, so they follow the header that is actually there.
 */
export function useChatHeaderHeight(): number {
  const ledger = useLedgerView();
  const shell = useAppShellOrNull();
  if (!shell) return CHAT_HEADER_HEIGHT;
  return ledger ? LEDGER_SHELL_HEADER_HEIGHT : SHELL_HEADER_HEIGHT;
}
