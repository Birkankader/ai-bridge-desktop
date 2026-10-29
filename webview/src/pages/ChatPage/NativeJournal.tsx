import { useChatStreamMessages } from '@/contexts/ChatStreamContext';
import { useTranslation } from '@/i18n';
import { useState } from 'react';

/** Complete original native/provider records remain inspectable after a reload. */
export function NativeJournal() {
  const messages = useChatStreamMessages();
  const events = messages.flatMap(message => message.nativeEvents ?? []);
  const { t } = useTranslation('chat');
  const [open, setOpen] = useState(false);
  if (!events.length) return null;
  return <details className="mx-4 my-2 text-xs text-text-tertiary" onToggle={event => setOpen(event.currentTarget.open)}><summary>{t('native.records')}</summary>
    {open && <>{events.some(frame => frame.event.type === 'mcp_response') && <p>{t('native.mcpOriginal')}</p>}
      <pre className="max-h-64 overflow-auto whitespace-pre-wrap break-all rounded border border-border-subtle bg-surface-hover p-2">{JSON.stringify(events, null, 2)}</pre></>}
  </details>;
}
