import { useState } from 'react';
import { useTranslation } from '@/i18n';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { useSettings } from '@/contexts/SettingsContext';
import { SettingKey } from '@/types/settings';
import { useNativeMcpServers } from '@/hooks/useNativeMcpServers';
import type { NativeMcpServer } from '@/shared';
import { ConversationDialog } from '@/components/ConversationTools/ConversationDialog';
import { NativeMcpForm } from './NativeMcpForm';
import { NativeMcpServerCard } from './NativeMcpServerCard';
import { Button } from '@/components/Button';

interface Props { embedded?: boolean; onClose: () => void }

export function NativeMcpPanel({ embedded = false, onClose }: Props) {
  const { t } = useTranslation('settings');
  const state = useNativeMcpServers();
  const [editor, setEditor] = useState<NativeMcpServer | 'create' | null>(null);
  const { updateSettingWithScope } = useSettings();
  // Written to and read back from the global file: a project never turns this on.
  const setCodeMode = async (checked: boolean) => {
    await updateSettingWithScope(SettingKey.MCP_CODE_MODE, checked, 'global');
    await state.refresh();
  };
  const content = <div className="space-y-4 overflow-auto p-4">
    <div className="space-y-2">
      <p className="m-0 text-body text-text-primary">{t('nativeMcp.description')}</p>
      <details className="text-xs text-text-secondary">
        <summary className="cursor-pointer">{t('mcpSetup.details')}</summary>
      <p dir="ltr" className="m-0 break-all font-mono text-label text-text-secondary">{state.configPath || '~/.ai-bridge/native-mcp.json'}</p>
      <p className="m-0 text-label leading-relaxed text-text-tertiary">{t('nativeMcp.protocols', { versions: state.supportedProtocolVersions.join(', ') || '2025-11-25, 2025-06-18, 2025-03-26, 2024-11-05, 2024-10-07' })}</p>
      <p className="m-0 text-label leading-relaxed text-text-tertiary">{t('nativeMcp.unsupported')}</p>
      <p className="m-0 text-label leading-relaxed text-text-tertiary">{t('nativeMcp.readyMeaning')}</p>
      </details>
    </div>
    <div className="flex items-start justify-between gap-4 rounded-lg border border-border-default p-4">
      <div><p className="m-0 text-body font-medium">{t('nativeMcp.codeModeLabel')}</p><p className="m-0 mt-1 text-label leading-relaxed text-text-secondary">{t('nativeMcp.codeModeDescription')}</p></div>
      <ToggleSwitch checked={state.codeMode === true} disabled={state.loading} onChange={checked => { void setCodeMode(checked); }} ariaLabel={t('nativeMcp.codeModeLabel')} />
    </div>
    {state.error && <p role="alert" className="text-sm text-state-error-fg">{state.error}</p>}
    {state.loading && <p role="status" className="text-sm">{t('nativeMcp.loading')}</p>}
    <div className="flex gap-2"><Button variant="line" size="lg" disabled={state.pending || !!editor} onClick={() => setEditor('create')}>{t('nativeMcp.add')}</Button>
      <Button variant="line" size="lg" disabled={state.pending} onClick={() => void state.refresh()}>{t('nativeMcp.refresh')}</Button></div>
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
