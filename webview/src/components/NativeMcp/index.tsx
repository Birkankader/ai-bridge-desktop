import { useEffect, useRef, useState } from 'react';
import { useTranslation } from '@/i18n';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { useSettings } from '@/contexts/SettingsContext';
import { SettingKey } from '@/types/settings';
import { Route } from '@/router';
import { openSettingsAt } from '@/utils/openSettingsAt';
import { useNativeMcpServers } from '@/hooks/useNativeMcpServers';
import type { NativeMcpServer } from '@/shared';
import { ConversationDialog } from '@/components/ConversationTools/ConversationDialog';
import { OpenPageButton } from '@/pages/SettingsPage/Behaviour/OpenPageButton';
import { NativeMcpForm } from './NativeMcpForm';
import { NativeMcpServerCard } from './NativeMcpServerCard';
import { Button } from '@/components/Button';

interface Props { embedded?: boolean; onClose: () => void }

export function NativeMcpPanel({ embedded = false, onClose }: Props) {
  const { t } = useTranslation('settings');
  const state = useNativeMcpServers();
  const [editor, setEditor] = useState<NativeMcpServer | 'create' | null>(null);
  // The form takes the focus with it when it closes, so it goes back to the button that opened it. A
  // server that was changed has a new card, so then to the button that adds one.
  const addRef = useRef<HTMLButtonElement>(null);
  const opener = useRef<Element | null>(null);
  const openEditor = (next: NativeMcpServer | 'create') => {
    opener.current = document.activeElement;
    setEditor(next);
  };
  useEffect(() => {
    if (editor || !opener.current) return;
    const back = opener.current.isConnected ? opener.current : addRef.current;
    opener.current = null;
    if (back instanceof HTMLElement) back.focus();
  }, [editor]);
  const { updateSettingWithScope } = useSettings();
  // Written to and read back from the global file: a project never turns this on.
  const setCodeMode = async (checked: boolean) => {
    await updateSettingWithScope(SettingKey.MCP_CODE_MODE, checked, 'global');
    await state.refresh();
  };
  const openPlugins = () => {
    // In a chat this panel is a dialog, which would stay over the page it opens.
    onClose();
    void openSettingsAt(Route.SETTINGS_PLUGINS, { settingId: 'plugins' });
  };
  // In Settings the box around this has the title and the space at its sides.
  const content = <div className={`space-y-4 ${embedded ? 'pb-5 pt-1' : 'overflow-auto p-4'}`}>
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
    {state.error && <p role="alert" className="text-sm text-state-error-fg">{state.error}</p>}
    <div className="flex gap-2"><Button ref={addRef} variant="line" size="lg" disabled={state.pending || !!editor} onClick={() => openEditor('create')}>{t('nativeMcp.add')}</Button>
      <Button variant="line" size="lg" disabled={state.pending} onClick={() => void state.refresh()}>{t('nativeMcp.refresh')}</Button></div>
    {editor && <NativeMcpForm key={editor === 'create' ? 'create' : editor.id} server={editor === 'create' ? undefined : editor} busy={state.pending} onSave={state.save} onCancel={() => setEditor(null)} />}
    {state.loading && <p role="status" className="m-0 text-sm text-text-secondary">{t('nativeMcp.loading')}</p>}
    {state.servers.map(server => <NativeMcpServerCard key={`${server.id}:${server.revision}`} server={server} busy={state.pending || !!editor}
      discoveryId={state.discoveries[server.id]} authenticating={!!state.auths[server.id]}
      onEnable={enabled => { void state.setEnabled(server, enabled); }}
      onDiscover={() => { void state.discover(server); }} onCancel={id => { void state.cancel(server.id, id); }}
      onAuthenticate={() => { void state.authenticate(server); }}
      onCancelAuth={() => { void state.cancelAuth(server); }}
      onEdit={() => openEditor(server)} onDelete={() => { void state.remove(server); }} />)}
    {!state.loading && <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
      <p className="m-0 text-sm text-text-secondary">{!state.error && !state.servers.length && `${t('nativeMcp.empty')} `}{t('nativeMcp.pluginServers')}</p>
      <OpenPageButton label={t('nativeMcp.openPlugins')} onClick={openPlugins} />
    </div>}
    <div className={`flex items-start justify-between gap-4 border-border-default ${embedded ? 'border-t pt-4' : 'rounded-lg border p-4'}`}>
      <div><p className="m-0 text-body font-medium">{t('nativeMcp.codeModeLabel')}</p><p className="m-0 mt-1 text-label leading-relaxed text-text-secondary">{t('nativeMcp.codeModeDescription')}</p></div>
      <ToggleSwitch checked={state.codeMode === true} disabled={state.loading} onChange={checked => { void setCodeMode(checked); }} ariaLabel={t('nativeMcp.codeModeLabel')} />
    </div>
  </div>;
  return embedded ? content : <ConversationDialog title={t('common:mcpModal.title')} onClose={onClose}>{content}</ConversationDialog>;
}
