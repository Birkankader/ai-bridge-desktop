import { useEffect, useRef, useState } from 'react';
import { useTranslation } from '@/i18n';
import type { NativeMcpServer } from '@/shared';
import { Button } from '@/components/Button';
import { Detail, DetailList, ItemNotice, StatusChip, type StatusTone } from '@/pages/SettingsPage/common/SettingDetails';

const STATUS_TONE: Record<NativeMcpServer['status'], StatusTone> = {
  disabled: 'neutral',
  idle: 'neutral',
  discovering: 'pending',
  ready: 'success',
  failed: 'error',
  'needs-auth': 'warning',
};

interface Props {
  server: NativeMcpServer; busy: boolean; discoveryId?: string; authenticating?: boolean;
  onEnable: (enabled: boolean) => void; onDiscover: () => void; onCancel: (discoveryId: string) => void;
  onAuthenticate: () => void; onCancelAuth: () => void;
  onEdit: () => void; onDelete: () => void;
}

export function NativeMcpServerCard({ server, busy, discoveryId, authenticating = false, onEnable, onDiscover, onCancel, onAuthenticate, onCancelAuth, onEdit, onDelete }: Props) {
  const { t } = useTranslation('settings');
  const [confirmEnable, setConfirmEnable] = useState(false);
  // The question takes the pressed button with it: the focus goes back to the one that opened it,
  // which turns the server off again once it is on.
  const power = useRef<HTMLButtonElement>(null);
  const asked = useRef(false);
  useEffect(() => {
    if (confirmEnable) asked.current = true;
    if (confirmEnable || busy || !asked.current) return;
    asked.current = false;
    if (document.activeElement === document.body) power.current?.focus();
  }, [busy, confirmEnable]);
  const operation = discoveryId ?? (server.status === 'discovering' ? server.discoveryId : undefined);
  const discovering = !!discoveryId || server.status === 'discovering';
  const status = discovering ? 'discovering' : server.status;
  const stdio = server.config.type === 'stdio' ? server.config : null;
  return <section role="group" aria-label={server.name} className="space-y-3 rounded-lg border border-border-default bg-surface-raised p-4">
    <div>
      <div className="flex flex-wrap items-center gap-x-2 gap-y-1"><h3 className="m-0 text-title font-medium text-text-primary">{server.name}</h3>
        <StatusChip tone={STATUS_TONE[status]}>{t(`nativeMcp.status.${status}`)}</StatusChip></div>
      {server.error && <ItemNotice tone="error" role="alert">{server.error}</ItemNotice>}
      <DetailList>
        <Detail label={t(stdio ? 'nativeMcp.commandLabel' : 'nativeMcp.urlLabel')}>
          <code dir="ltr" className="break-all font-mono text-label">{stdio ? `${stdio.command} ${stdio.args.join(' ')}` : (server.config as { url: string }).url}</code>
        </Detail>
        {stdio && <Detail label={t('nativeMcp.cwdLabel')}><code dir="ltr" className="break-all font-mono text-label">{stdio.cwd}</code></Detail>}
        <Detail label={t('nativeMcp.revisionLabel')}><code dir="ltr" className="break-all font-mono text-caption text-text-secondary">{server.revision}</code></Detail>
        {server.negotiatedProtocolVersion && <Detail label={t('nativeMcp.negotiatedLabel')}>{server.negotiatedProtocolVersion}</Detail>}
      </DetailList>
    </div>
    {authenticating && <div role="status" className="space-y-2 rounded-md border border-border-default p-3">
      <p className="m-0 text-label">{t('nativeMcp.signingIn')}</p>
      <Button variant="line" size="sm" onClick={onCancelAuth}>{t('nativeMcp.cancelSignIn')}</Button>
    </div>}
    <div className="flex flex-wrap gap-2">
      {server.enabled ? <Button ref={power} variant="line" size="sm" disabled={busy} onClick={() => onEnable(false)}>{t('nativeMcp.disable')}</Button>
        : <Button ref={power} variant="line" size="sm" aria-expanded={confirmEnable} disabled={busy || discovering} onClick={() => setConfirmEnable(true)}>{t('nativeMcp.enable')}</Button>}
      {server.enabled && server.status === 'needs-auth' && !authenticating && <Button variant="line" size="sm" disabled={busy} onClick={onAuthenticate}>{t('nativeMcp.signIn')}</Button>}
      <Button variant="line" size="sm" disabled={busy || !server.enabled || discovering} onClick={onDiscover}>{t('nativeMcp.discover')}</Button>
      {operation && <Button variant="line" size="sm" onClick={() => onCancel(operation)}>{t('nativeMcp.cancelDiscovery')}</Button>}
      <Button variant="line" size="sm" disabled={busy || discovering} onClick={onEdit}>{t('nativeMcp.edit')}</Button>
      <Button variant="line" size="sm" disabled={busy} onClick={onDelete}>{t('nativeMcp.delete')}</Button>
    </div>
    {confirmEnable && !server.enabled && <section className="space-y-3 rounded-md border border-border-default p-3">
      <p className="m-0 text-label leading-relaxed">{t('nativeMcp.enableMeaning')}</p>
      <pre className="m-0 max-h-64 overflow-auto whitespace-pre-wrap break-all rounded-md bg-surface-sunken p-2 text-xs">{JSON.stringify(server.config, null, 2)}</pre>
      <div className="flex flex-wrap gap-2">
        <Button variant="line" size="sm" disabled={busy} onClick={() => { setConfirmEnable(false); onEnable(true); }}>{t('nativeMcp.enableExact')}</Button>
        <Button variant="quiet" size="sm" disabled={busy} onClick={() => setConfirmEnable(false)}>{t('nativeMcp.cancel')}</Button>
      </div>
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
