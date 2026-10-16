import { WorkbenchMark } from '@/components/WorkbenchMark';
import { ModelTag } from '../ChatInput/ModelTag';
import { SessionDropdown } from './SessionDropdown';
import { WorkingDirDropdown } from './WorkingDirDropdown';
import { OverflowMenu } from './dock/OverflowMenu';
import { NewTabButton } from './NewTabButton';
import { ConversationToolsButton } from '@/components/ConversationTools/ConversationToolsButton';
import { useDocumentTitle } from '@/hooks';
import { useSessionContext } from '@/contexts/SessionContext';
import { useChatStreamContext } from '@/contexts/ChatStreamContext';
import { useNotificationSound } from '@/notifications';

export function SessionHeader() {
  const { currentSession, currentSessionId } = useSessionContext();
  const { isStreaming, error } = useChatStreamContext();
  const { selection } = useNotificationSound();
  useDocumentTitle(currentSession?.title || null, currentSessionId === null, isStreaming, selection, error);

  return (
    <div className="workbench-session-header">
      <div className="workbench-session-toolbar">
        <div className="workbench-session-identity">
          <WorkbenchMark />
          <span className="workbench-session-name">Claude</span>
          <ModelTag />
        </div>
        <div className="flex items-center gap-1 shrink-0">
          <ConversationToolsButton />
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
