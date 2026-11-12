import { useCallback, useEffect, useState } from 'react';
import { useBridge } from '@/hooks/useBridge';
import { MessageType, type NativePlugin, type NativePluginList } from '@/shared';
import { useTranslation } from '@/i18n';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { SettingSection } from '../common';

const FOCUS = 'focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:border-border-focus';
const BUTTON = `rounded-md border border-border-default px-3 py-1 text-sm text-text-primary hover:bg-surface-overlay disabled:opacity-45 ${FOCUS}`;

const STATE_KEY = {
  on: 'plugins.stateOn', off: 'plugins.stateOff', changed: 'plugins.stateChanged', broken: 'plugins.stateBroken',
} as const;

function Names({ title, names }: { title: string; names?: string[] }) {
  if (!names?.length) return null;
  return <p className="m-0 text-xs text-text-secondary">
    {title}: <span dir="ltr" className="font-mono">{names.join(' · ')}</span></p>;
}

/**
 * Plugins: folders of commands, skills, agents, command hooks and MCP servers under the app's own
 * data folder. Each is off until enabled here, for the exact contents shown; a changed folder is off
 * again. Its hooks and its servers each need the same further step as the user's own.
 *
 * The plugins the app ships are listed first. They are on until turned off and cannot be deleted.
 */
export function PluginsPanel() {
  const { t } = useTranslation('settings');
  const { send, isConnected } = useBridge();
  const [list, setList] = useState<NativePluginList | null>(null);
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);

  const apply = useCallback(async (messageType: MessageType, payload: Record<string, unknown>) => {
    setBusy(true);
    setError('');
    try {
      setList(await send<NativePluginList>(messageType, payload));
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setBusy(false);
    }
  }, [send]);

  useEffect(() => {
    if (isConnected) void apply(MessageType.GET_NATIVE_PLUGINS, {});
  }, [apply, isConnected]);

  // Opening the folder changes nothing, so it must not replace the list with its own answer.
  const openFolder = async () => {
    setError('');
    try {
      await send(MessageType.OPEN_NATIVE_PLUGINS_FOLDER, {});
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    }
  };

  const row = (plugin: NativePlugin) => {
    // The app's own: compiled in, so there is nothing to delete and no contents to confirm.
    const fromApp = plugin.source === 'app';
    const description = fromApp
      ? t(`plugins.app.${plugin.name}`, { defaultValue: plugin.description ?? '' })
      : plugin.description;
    return (
    <li key={plugin.name} className="space-y-1 py-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="min-w-0 flex-1 basis-56">
          <p className="m-0 text-sm text-text-primary">
            {plugin.name}{plugin.version ? ` ${plugin.version}` : ''}
            <span className="ms-2 text-xs text-text-tertiary">{t(STATE_KEY[plugin.state])}</span>
            {fromApp && <span className="ms-2 rounded border border-border-default px-1.5 py-0.5 text-xs text-text-secondary">{t('plugins.fromApp')}</span>}
          </p>
          {description && <p className="m-0 text-xs text-text-secondary">{description}</p>}
        </div>
        {plugin.state !== 'broken' && <ToggleSwitch checked={plugin.state === 'on'} disabled={busy}
          ariaLabel={plugin.name}
          onChange={enabled => { void apply(MessageType.SET_NATIVE_PLUGIN_ENABLED, { name: plugin.name, enabled, sha256: plugin.sha256 }); }} />}
        {!fromApp && <button type="button" disabled={busy} className={BUTTON}
          onClick={() => { void apply(MessageType.DELETE_NATIVE_PLUGIN, { name: plugin.name }); }}>
          {t('plugins.delete')}
        </button>}
      </div>
      {plugin.problem && <p className="m-0 text-sm text-state-warning-fg">{plugin.problem}</p>}
      <Names title={t('plugins.commands')} names={plugin.commands} />
      <Names title={t('plugins.skills')} names={plugin.skills} />
      <Names title={t('plugins.agents')} names={plugin.agents} />
      {Boolean(plugin.hooks?.length) && <div className="space-y-1">
        <p className="m-0 text-xs text-text-secondary">{t('plugins.hooks')}</p>
        <ul className="m-0 list-none p-0">
          {plugin.hooks?.map((hook, index) => <li key={index} dir="ltr" className="break-all font-mono text-xs text-text-primary">
            {hook.event}{hook.matcher ? ` · ${hook.matcher}` : ''} · {hook.command}</li>)}
        </ul>
        {plugin.state === 'on' && (plugin.hooksEnabled
          ? <p className="m-0 text-xs text-text-tertiary">{t('plugins.hooksEnabled')}</p>
          : <button type="button" disabled={busy} className={BUTTON}
            onClick={() => { void apply(MessageType.ENABLE_NATIVE_PLUGIN_HOOKS, { name: plugin.name, sha256: plugin.sha256 }); }}>
            {t('plugins.enableHooks')}
          </button>)}
      </div>}
      {Boolean(plugin.servers?.length) && <div>
        <p className="m-0 text-xs text-text-secondary">{t('plugins.servers')}</p>
        <ul className="m-0 list-none p-0">
          {plugin.servers?.map(server => <li key={server.name} dir="ltr" className="break-all font-mono text-xs text-text-primary">
            {server.name} · {server.config.command ?? server.config.url ?? ''}</li>)}
        </ul>
      </div>}
    </li>
    );
  };

  const plugins = list?.plugins ?? [];
  return (
    <SettingSection
      title={t('plugins.title')}
      description={t('plugins.description')}
      titleAction={<div className="flex gap-2">
        <button type="button" disabled={!isConnected || busy} className={BUTTON}
          onClick={() => { void apply(MessageType.INSTALL_NATIVE_PLUGIN, {}); }}>
          {t('plugins.install')}
        </button>
        <button type="button" disabled={!isConnected} className={BUTTON} onClick={() => { void openFolder(); }}>
          {t('plugins.openFolder')}
        </button>
      </div>}
    >
      {error && <p role="alert" className="pb-2 text-sm text-state-error-fg">{error}</p>}
      {list?.notice && <p className="pb-2 text-sm text-state-warning-fg">{t('plugins.choicesBroken', { reason: list.notice })}</p>}
      {isConnected && list && plugins.length === 0 && <p className="py-2 text-sm text-text-secondary">{t('plugins.empty')}</p>}
      {plugins.length > 0 && <ul className="m-0 list-none divide-y divide-border-default p-0">{plugins.map(row)}</ul>}
    </SettingSection>
  );
}
