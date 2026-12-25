import { useState } from 'react';
import { MessageType, type NativePlugin, type NativePluginReadiness, type NativePluginServer } from '@/shared';
import { useTranslation } from '@/i18n';
import { Button } from '@/components/Button';
import { Select } from '@/components/Select';
import { Detail, ItemNotice, StatusChip, type StatusTone } from '../common';

const READINESS_TONE: Record<NativePluginReadiness, StatusTone> = {
  ready: 'success',
  active: 'success',
  waiting: 'pending',
  preparing: 'pending',
  missing: 'warning',
  unsupported: 'neutral',
  failed: 'error',
};

const BROWSERS: Record<string, string> = { msedge: 'Microsoft Edge', chrome: 'Google Chrome' };

export type Apply = (messageType: MessageType, payload: Record<string, unknown>) => Promise<void>;

/** Where one of the app's plugins stands here: a word beside its name, never "ready" when it is not. */
export function ReadinessBadge({ plugin }: { plugin: NativePlugin }) {
  const { t } = useTranslation('settings');
  if (!plugin.readiness) return null;
  const { state } = plugin.readiness;
  return <StatusChip tone={READINESS_TONE[state]} data-readiness={state}>{t(`plugins.readiness.${state}`)}</StatusChip>;
}

/** Why one of the app's plugins is not ready, under its description. */
export function ReadinessNotice({ plugin }: { plugin: NativePlugin }) {
  const { t } = useTranslation('settings');
  const readiness = plugin.readiness;
  if (!readiness?.detail) return null;
  // What a plugin waits for is said in the UI's language where the catalog has it, else as the core said it.
  const detail = readiness.state === 'waiting'
    ? t(`plugins.waiting.${plugin.name}`, { defaultValue: readiness.detail })
    : readiness.detail;
  const tone = readiness.state === 'failed' ? 'error' : readiness.state === 'missing' ? 'warning' : 'pending';
  return <ItemNotice tone={tone}>{detail}</ItemNotice>;
}

/** The plugin is on and a server of it cannot start: it needs a key and has none. */
const lacksKey = (plugin: NativePlugin, { credential }: NativePluginServer) => (
  plugin.state === 'on' && credential !== undefined && !credential.optional && !credential.saved
);

/** The plugin is on and its own install did not go through, which only "Install again" tries once more. */
const lacksInstall = ({ state, runtime, readiness, installNotes = [] }: NativePlugin) => (
  state === 'on' && Boolean(runtime?.python)
  && (readiness?.state === 'missing' || readiness?.state === 'failed' || installNotes.length > 0)
);

/** What the closed line says of {@link AppPluginDetails}: how a key stands, and Ponytail's level. */
export function useAppPluginSummary(plugin: NativePlugin): string[] {
  const { t } = useTranslation('settings');
  const words: string[] = [];
  for (const server of plugin.servers ?? []) {
    if (!server.credential || lacksKey(plugin, server)) continue;
    const { saved, optional } = server.credential;
    words.push(saved ? t('plugins.inside.keySaved') : optional ? t('plugins.inside.keyOptional') : t('plugins.inside.keyNeeded'));
  }
  if (plugin.state === 'on' && plugin.levels) {
    const level = plugin.level ?? 'full';
    words.push(t('plugins.inside.level', { level: t(`plugins.levels.${level}`, { defaultValue: level }) }));
  }
  return words;
}

/**
 * The facts only the app's own plugins have, as rows of the plugin's detail list: what it needs
 * here, its key, Ponytail's level, and where it comes from. With `lacking`, only the rows the user
 * can put a plugin right with that does not work; without it, all the others.
 */
export function AppPluginDetails({ plugin, lacking = false, busy, apply, setLevel }: {
  plugin: NativePlugin; lacking?: boolean; busy: boolean; apply: Apply; setLevel: (level: string) => Promise<void>;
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
  const origin = source && [source.url, source.package ?? source.commit?.slice(0, 12)].filter(Boolean).join(' · ');
  const keyed = (plugin.servers ?? []).filter(server => server.credential && lacksKey(plugin, server) === lacking);
  return <>
    {needs.length > 0 && lacksInstall(plugin) === lacking && <Detail label={t('plugins.needs')}>
      <span>{needs.join(' · ')}</span>
      {on && runtime?.python && <Button variant="line" size="sm" className="ms-3"
        disabled={busy || plugin.readiness?.state === 'preparing'}
        onClick={() => { void apply(MessageType.REINSTALL_NATIVE_PLUGIN, { name: plugin.name }); }}>
        {t('plugins.reinstall')}</Button>}
    </Detail>}
    {keyed.map(server => <Detail key={server.name} label={t('plugins.key')}>
      <KeyField plugin={plugin.name} credential={server.credential!} busy={busy} apply={apply} />
    </Detail>)}
    {!lacking && on && plugin.levels && <Detail label={t('plugins.level')}>
      <Select value={plugin.level ?? 'full'} disabled={busy} ariaLabel={t('plugins.level')}
        options={plugin.levels.map(level => ({ value: level, label: t(`plugins.levels.${level}`, { defaultValue: level }) }))}
        onChange={level => { void setLevel(level); }} />
    </Detail>}
    {!lacking && origin && <Detail label={t('plugins.source')}>
      <span dir="ltr" className="break-all font-mono text-caption text-text-secondary">{origin}</span>
    </Detail>}
    {!lacking && source?.license && <Detail label={t('plugins.license')}><span dir="ltr">{source.license}</span></Detail>}
  </>;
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
  return <div>
    <div className="flex max-w-md gap-2">
      <input type="password" autoComplete="new-password" aria-label={t('plugins.key')} value={draft} disabled={busy}
        placeholder={credential.saved ? t('plugins.keySaved') : t('plugins.key')}
        className="h-[28px] min-w-0 flex-1 rounded-md border border-border-control bg-surface-base px-2.5 text-body text-text-primary focus-visible:border-border-focus focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-border-focus"
        onChange={event => setDraft(event.target.value)} onBlur={() => { if (draft.trim()) save(draft.trim()); }} />
      {credential.saved && <Button variant="line" disabled={busy} onClick={() => save('')}>
        {t('plugins.removeKey')}</Button>}
    </div>
    {credential.optional && !credential.saved && <p className="m-0 mt-1 text-caption text-text-tertiary">{t('plugins.keyOptional')}</p>}
  </div>;
}
