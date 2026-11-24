import { ShellHeader } from './ShellHeader';
import { useAppShellOrNull } from '@/components/AppShell/AppShellContext';
import { useDocumentTitle } from '@/hooks';
import { useSessionContext } from '@/contexts/SessionContext';
import { useChatStreamContext } from '@/contexts/ChatStreamContext';
import { useNotificationSound } from '@/notifications';

/**
 * The top bar of a chat: the window's title, and the shell's single row. Every chat screen is in
 * the app shell, whose rail holds the chats, the folders and New chat; without a shell (a test that
 * renders the page alone) the row is left out.
 */
export function SessionHeader() {
  const { currentSession, currentSessionId } = useSessionContext();
  const { isStreaming, error } = useChatStreamContext();
  const { selection } = useNotificationSound();
  useDocumentTitle(currentSession?.title || null, currentSessionId === null, isStreaming, selection, error);
  const shell = useAppShellOrNull();
  return shell ? <ShellHeader /> : null;
}
