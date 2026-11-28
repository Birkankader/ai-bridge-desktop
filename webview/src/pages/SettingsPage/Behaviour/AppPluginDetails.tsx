import { useState } from 'react';
import { MessageType, type NativePlugin, type NativePluginReadiness } from '@/shared';
import { useTranslation } from '@/i18n';
import { Button } from '@/components/Button';
import { Select } from '@/components/Select';

const READINESS_TONE: Record<NativePluginReadiness, string> = {
  ready: 'text-state-success-fg',
  active: 'text-state-success-fg',
  waiting: 'text-state-pending-fg',
  preparing: 'text-state-pending-fg',
  missing: 'text-state-warning-fg',
  unsupported: 'text-text-tertiary',
  failed: 'text-state-error-fg',
};

const BROWSERS: Record<string, string> = { msedge: 'Microsoft Edge', chrome: 'Google Chrome' };

type Apply = (messageType: MessageType, payload: Record<string, unknown>) => Promise<void>;

/** Where one of the app's plugins stands here: a word beside its name, never "ready" when it is not. */
export function ReadinessBadge({ plugin }: { plugin: NativePlugin }) {
  const { t } = useTranslation('settings');
  if (!plugin.readiness) return null;
  const { state } = plugin.readiness;
  return <span className={`ms-2 text-xs ${READINESS_TONE[state]}`} data-readiness={state}>
    {t(`plugins.readiness.${state}`)}</span>;
}

/**
 * What only the app's own plugins have: why one is not ready, where it comes from, what it needs
 * here, what its install said, its key and Ponytail's level.
 */
export function AppPluginDetails({ plugin, busy, apply, setLevel }: {
  plugin: NativePlugin; busy: boolean; apply: Apply; setLevel: (level: string) => Promise<void>;
}) {
  const { t } = useTranslation('settings');
  const on = plugin.state === 'on';
  const source = plugin.sourceInfo;
  const runtime = plugin.runtime;
  const needs = [
    runtime?.node ? t('plugins.needsNode', { version: runtime.node }) : null,
    runtime?.browser ? BROWSERS[runtime.browser] ?? runtime.browser : null,
    runtime?.python ? t('plugins.needsPython', { package: runtime.python.package, version: runtime.python.version }) : null,
  ].filter(Boolean);
  // What a plugin waits for is said in the UI's language where the catalog has it, else as the core said it.
  const detail = plugin.readiness?.detail && (plugin.readiness.state === 'waiting'
    ? t(`plugins.waiting.${plugin.name}`, { defaultValue: plugin.readiness.detail })
    : plugin.readiness.detail);
  return <div className="space-y-1">
    {detail && <p className={`m-0 text-xs ${READINESS_TONE[plugin.readiness!.state]}`}>{detail}</p>}
    {source && <p className="m-0 text-xs text-text-tertiary">
      {t('plugins.source')}: <span dir="ltr" className="break-all font-mono">
        {[source.url, source.package ?? source.commit?.slice(0, 12)].filter(Boolean).join(' · ')}</span>
      {source.license && <> · {t('plugins.license')}: <span dir="ltr">{source.license}</span></>}
    </p>}
    {needs.length > 0 && <p className="m-0 text-xs text-text-tertiary">{t('plugins.needs')}: {needs.join(' · ')}</p>}
    {plugin.installNotes?.map((note, index) => <p key={index} className="m-0 text-xs text-state-warning-fg">{note}</p>)}
    {on && plugin.levels && <div className="flex items-center gap-2">
      <span className="text-xs text-text-secondary">{t('plugins.level')}</span>
      <Select value={plugin.level ?? 'full'} disabled={busy} ariaLabel={t('plugins.level')}
        options={plugin.levels.map(level => ({ value: level, label: t(`plugins.levels.${level}`, { defaultValue: level }) }))}
        onChange={level => { void setLevel(level); }} />
    </div>}
    {plugin.servers?.filter(server => server.credential).map(server => <KeyField key={server.name}
      plugin={plugin.name} credential={server.credential!} busy={busy} apply={apply} />)}
    {on && runtime?.python && <Button variant="line" size="sm" disabled={busy || plugin.readiness?.state === 'preparing'}
      onClick={() => { void apply(MessageType.REINSTALL_NATIVE_PLUGIN, { name: plugin.name }); }}>
      {t('plugins.reinstall')}</Button>}
  </div>;
}

/** The key a plugin sends to its own service: saved on blur into the credential store, never shown. */
function KeyField({ plugin, credential, busy, apply }: {
  plugin: string; credential: { id: string; optional: boolean; saved: boolean }; busy: boolean; apply: Apply;
}) {
  const { t } = useTranslation('settings');
  const [draft, setDraft] = useState('');
  const save = (value: string) => {
    setDraft('');
    void apply(MessageType.SET_NATIVE_PLUGIN_KEY, { name: plugin, id: credential.id, value });
  };
  return <div className="space-y-1">
    <div className="flex gap-2">
      <input type="password" autoComplete="new-password" aria-label={t('plugins.key')} value={draft} disabled={busy}
        placeholder={credential.saved ? t('plugins.keySaved') : t('plugins.key')}
        className="min-w-0 flex-1 rounded border border-border-control bg-surface-overlay px-3 py-1 text-sm"
        onChange={event => setDraft(event.target.value)} onBlur={() => { if (draft.trim()) save(draft.trim()); }} />
      {credential.saved && <Button variant="line" size="sm" disabled={busy} onClick={() => save('')}>
        {t('plugins.removeKey')}</Button>}
    </div>
    {!credential.saved && <p className="m-0 text-xs text-text-tertiary">
      {credential.optional ? t('plugins.keyOptional') : t('plugins.keyRequired')}</p>}
  </div>;
}
