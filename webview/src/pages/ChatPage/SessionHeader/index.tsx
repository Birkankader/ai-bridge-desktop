import { WorkbenchMark } from '@/components/WorkbenchMark';
import { SessionDropdown } from './SessionDropdown';
import { WorkingDirDropdown } from './WorkingDirDropdown';
import { Dock } from './dock/Dock';
import { OverflowMenu } from './dock/OverflowMenu';
import { NewTabButton } from './NewTabButton';
import { ShellHeader } from './ShellHeader';
import { useAppShellOrNull } from '@/components/AppShell/AppShellContext';
import { ConversationToolsButton } from '@/components/ConversationTools/ConversationToolsButton';
import { useDocumentTitle } from '@/hooks';
import { useSessionContext } from '@/contexts/SessionContext';
import { useChatStreamContext } from '@/contexts/ChatStreamContext';
import { useNotificationSound } from '@/notifications';
import { agentName, useChatHarness } from '@/hooks/useChatHarness';

export function SessionHeader() {
  const { currentSession, currentSessionId } = useSessionContext();
  const { isStreaming, error } = useChatStreamContext();
  const { selection } = useNotificationSound();
  const harness = useChatHarness();
  useDocumentTitle(currentSession?.title || null, currentSessionId === null, isStreaming, selection, error);
  const shell = useAppShellOrNull();

  // Inside the app shell the rail holds the session list, the project switcher
  // and the new-chat action, so the two-row toolbar gives way to the shell's
  // single quiet row. Everywhere else the toolbar is as it was.
  if (shell) return <ShellHeader />;

  return (
    <div className="workbench-session-header">
      <div className="workbench-session-toolbar">
        <div className="workbench-session-identity">
          <WorkbenchMark />
          <span className="workbench-session-name">{agentName(harness)}</span>
        </div>
        <div className="flex items-center gap-1 shrink-0">
          <ConversationToolsButton />
          <Dock />
          <OverflowMenu />
        </div>
      </div>
      <div className="workbench-session-context">
        <WorkingDirDropdown />
        <div className="workbench-session-picker"><SessionDropdown /></div>
        <NewTabButton />
      </div>
    </div>
  );
}
