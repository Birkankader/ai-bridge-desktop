import { useState } from 'react';
import { useTranslation } from '@/i18n';
import { useNativeMcpServers } from '@/hooks/useNativeMcpServers';
import type { NativeMcpServer } from '@/shared';
import { ConversationDialog } from '@/components/ConversationTools/ConversationDialog';
import { NativeMcpForm } from './NativeMcpForm';
import { NativeMcpServerCard } from './NativeMcpServerCard';

interface Props { embedded?: boolean; onClose: () => void }

export function NativeMcpPanel({ embedded = false, onClose }: Props) {
  const { t } = useTranslation('settings');
  const state = useNativeMcpServers();
  const [editor, setEditor] = useState<NativeMcpServer | 'create' | null>(null);
  const content = <div className="space-y-3 overflow-auto p-4">
    <p className="text-sm">{t('nativeMcp.description')}</p>
    <p className="break-all font-mono text-xs text-text-secondary">{state.configPath || '~/.ai-bridge/native-mcp.json'}</p>
    <p className="text-xs text-text-secondary">{t('nativeMcp.protocols', { versions: state.supportedProtocolVersions.join(', ') || '2025-11-25, 2025-06-18, 2025-03-26, 2024-11-05, 2024-10-07' })}</p>
    <p className="text-xs text-text-secondary">{t('nativeMcp.unsupported')}</p>
    <p className="text-xs text-text-secondary">{t('nativeMcp.readyMeaning')}</p>
    {state.error && <p role="alert" className="text-sm text-state-error-fg">{state.error}</p>}
    {state.loading && <p role="status" className="text-sm">{t('nativeMcp.loading')}</p>}
    <div className="flex gap-2"><button className="rounded border border-border-default px-3 py-2 text-sm" disabled={state.pending || !!editor} onClick={() => setEditor('create')}>{t('nativeMcp.add')}</button>
      <button className="rounded border border-border-default px-3 py-2 text-sm" disabled={state.pending} onClick={() => void state.refresh()}>{t('nativeMcp.refresh')}</button></div>
    {editor && <NativeMcpForm key={editor === 'create' ? 'create' : editor.id} server={editor === 'create' ? undefined : editor} busy={state.pending} onSave={state.save} onCancel={() => setEditor(null)} />}
    {!state.loading && !state.servers.length && <p className="text-sm text-text-secondary">{t('nativeMcp.empty')}</p>}
    {state.servers.map(server => <NativeMcpServerCard key={`${server.id}:${server.revision}`} server={server} busy={state.pending || !!editor}
      discoveryId={state.discoveries[server.id]} authenticating={!!state.auths[server.id]}
      onEnable={enabled => { void state.setEnabled(server, enabled); }}
      onDiscover={() => { void state.discover(server); }} onCancel={id => { void state.cancel(server.id, id); }}
      onAuthenticate={() => { void state.authenticate(server); }}
      onCancelAuth={() => { void state.cancelAuth(server); }}
      onEdit={() => setEditor(server)} onDelete={() => { void state.remove(server); }} />)}
  </div>;
  return embedded ? content : <ConversationDialog title={t('nav.mcp')} onClose={onClose}>{content}</ConversationDialog>;
}
