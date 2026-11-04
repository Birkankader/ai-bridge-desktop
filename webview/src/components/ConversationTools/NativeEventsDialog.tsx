import { useChatStreamContext, useChatStreamMessages } from '@/contexts/ChatStreamContext';
import { useTranslation } from '@/i18n';
import { ConversationDialog } from './ConversationDialog';

/**
 * Every original native/provider record of this conversation, complete, in a
 * dialog reached from the conversation tools (readability brief, "Developer
 * data in the transcript"). Nothing is deleted: the raw JSON moved out of the
 * reading flow, not away. While a chat runs its streaming records are kept
 * short (`appendLive`), and the dialog says so; reopening the chat reads them
 * all from the journal.
 */
export function NativeEventsDialog({ onClose }: { onClose: () => void }) {
  const messages = useChatStreamMessages();
  const { hasMoreOlder } = useChatStreamContext();
  const events = messages.flatMap(message => message.nativeEvents ?? []);
  const { t } = useTranslation('chat');
  return <ConversationDialog title={t('native.records')} onClose={onClose}>
    {!events.length ? <p className="p-4 text-sm text-text-secondary">{t('native.recordsEmpty')}</p> : (
      <div className="space-y-2 overflow-auto p-4">
        <p className="text-xs text-text-secondary">{t('native.recordsHint')}</p>
        {hasMoreOlder && <p className="text-xs text-text-secondary">{t('native.recordsNotLoaded')}</p>}
        {messages.some(message => message.nativeEventsShortened) && <p className="text-xs text-text-secondary">{t('native.recordsShortened')}</p>}
        {events.some(frame => frame.event.type === 'mcp_response') && <p className="text-xs text-text-secondary">{t('native.mcpOriginal')}</p>}
        <pre className="max-h-[60vh] overflow-auto whitespace-pre-wrap break-all rounded border border-border-subtle bg-surface-hover p-2 font-mono text-xs">
          {JSON.stringify(events, null, 2)}
        </pre>
      </div>
    )}
  </ConversationDialog>;
}
