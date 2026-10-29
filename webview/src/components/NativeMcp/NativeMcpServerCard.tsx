import { useState } from 'react';
import { useTranslation } from '@/i18n';
import type { NativeMcpServer } from '@/shared';

interface Props {
  server: NativeMcpServer; busy: boolean; discoveryId?: string; authenticating?: boolean;
  onEnable: (enabled: boolean) => void; onDiscover: () => void; onCancel: (discoveryId: string) => void;
  onAuthenticate: () => void; onCancelAuth: () => void;
  onEdit: () => void; onDelete: () => void;
}

const buttonClass = 'rounded border border-border-default px-3 py-1.5 text-xs disabled:opacity-50';

export function NativeMcpServerCard({ server, busy, discoveryId, authenticating = false, onEnable, onDiscover, onCancel, onAuthenticate, onCancelAuth, onEdit, onDelete }: Props) {
  const { t } = useTranslation('settings');
  const [confirmEnable, setConfirmEnable] = useState(false);
  const operation = discoveryId ?? (server.status === 'discovering' ? server.discoveryId : undefined);
  const discovering = !!discoveryId || server.status === 'discovering';
  return <section className="space-y-2 rounded border border-border-default p-3">
    <div className="flex flex-wrap items-center justify-between gap-2"><h3 className="text-sm font-medium">{server.name}</h3>
      <span className="text-xs text-text-secondary">{t(`nativeMcp.status.${discovering ? 'discovering' : server.status}`)}</span></div>
    <p className="break-all font-mono text-xs">{server.config.type === 'stdio' ? `${server.config.command} ${server.config.args.join(' ')}` : server.config.url}</p>
    {server.config.type === 'stdio' && <p className="break-all font-mono text-xs">cwd: {server.config.cwd}</p>}
    <p className="break-all text-xs text-text-secondary">{t('nativeMcp.revision', { revision: server.revision })}</p>
    {server.negotiatedProtocolVersion && <p className="text-xs">{t('nativeMcp.negotiated', { version: server.negotiatedProtocolVersion })}</p>}
    {server.error && <p role="alert" className="text-xs text-state-error-fg">{server.error}</p>}
    {authenticating && <div role="status" className="space-y-1 rounded border border-border-default p-2">
      <p className="text-xs">{t('nativeMcp.signingIn')}</p>
      <button type="button" className={buttonClass} onClick={onCancelAuth}>{t('nativeMcp.cancelSignIn')}</button>
    </div>}
    <div className="flex flex-wrap gap-2">
      {server.enabled ? <button className={buttonClass} disabled={busy} onClick={() => onEnable(false)}>{t('nativeMcp.disable')}</button>
        : <button className={buttonClass} disabled={busy || discovering} onClick={() => setConfirmEnable(true)}>{t('nativeMcp.enable')}</button>}
      {server.enabled && server.status === 'needs-auth' && !authenticating && <button className={buttonClass} disabled={busy} onClick={onAuthenticate}>{t('nativeMcp.signIn')}</button>}
      <button className={buttonClass} disabled={busy || !server.enabled || discovering} onClick={onDiscover}>{t('nativeMcp.discover')}</button>
      {operation && <button className={buttonClass} onClick={() => onCancel(operation)}>{t('nativeMcp.cancelDiscovery')}</button>}
      <button className={buttonClass} disabled={busy || discovering} onClick={onEdit}>{t('nativeMcp.edit')}</button>
      <button className={buttonClass} disabled={busy} onClick={onDelete}>{t('nativeMcp.delete')}</button>
    </div>
    {confirmEnable && !server.enabled && <section className="space-y-2 rounded border border-border-default p-3">
      <p className="text-xs">{t('nativeMcp.enableMeaning')}</p>
      <pre className="max-h-64 overflow-auto whitespace-pre-wrap break-all text-xs">{JSON.stringify(server.config, null, 2)}</pre>
      <button className={buttonClass} disabled={busy} onClick={() => { setConfirmEnable(false); onEnable(true); }}>{t('nativeMcp.enableExact')}</button>
      <button className={buttonClass} disabled={busy} onClick={() => setConfirmEnable(false)}>{t('nativeMcp.cancel')}</button>
    </section>}
    {server.tools && <details><summary className="cursor-pointer text-xs">{t('nativeMcp.tools', { count: server.tools.length })}</summary>
      {server.exposedTools?.map(tool => <p key={tool.modelName} className="break-all text-xs">{tool.originalName}{tool.unavailableReason ? ` — ${tool.unavailableReason}` : ''}</p>)}
      <pre className="max-h-64 overflow-auto whitespace-pre-wrap break-all text-xs">{JSON.stringify(server.tools, null, 2)}</pre></details>}
    {server.resourcesError && <p role="alert" className="text-xs text-state-warning-fg">{server.resourcesError}</p>}
    {server.resources && server.resources.length > 0 && <details><summary className="cursor-pointer text-xs">{t('nativeMcp.resources', { count: server.resources.length })}</summary>
      <pre className="max-h-64 overflow-auto whitespace-pre-wrap break-all text-xs">{JSON.stringify(server.resources, null, 2)}</pre></details>}
    {server.promptsError && <p role="alert" className="text-xs text-state-warning-fg">{server.promptsError}</p>}
    {server.prompts && server.prompts.length > 0 && <details><summary className="cursor-pointer text-xs">{t('nativeMcp.prompts', { count: server.prompts.length })}</summary>
      <pre className="max-h-64 overflow-auto whitespace-pre-wrap break-all text-xs">{JSON.stringify(server.prompts, null, 2)}</pre></details>}
    {server.originalDiscovery && <details><summary className="cursor-pointer text-xs">{t('nativeMcp.originalDiscovery')}</summary>
      <pre className="max-h-64 overflow-auto whitespace-pre-wrap break-all text-xs">{JSON.stringify(server.originalDiscovery, null, 2)}</pre></details>}
  </section>;
}
