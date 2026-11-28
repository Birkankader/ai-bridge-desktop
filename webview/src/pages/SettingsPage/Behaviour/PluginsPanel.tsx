import { useCallback, useEffect, useState } from 'react';
import { useBridge } from '@/hooks/useBridge';
import { MessageType, type NativePlugin, type NativePluginList } from '@/shared';
import { useTranslation } from '@/i18n';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { AppliesTo, SettingSection } from '../common';
import { Button } from '@/components/Button';
import { useSettings } from '@/contexts/SettingsContext';
import { SettingKey, type SettingsState } from '@/types/settings';
import { AppPluginDetails, ReadinessBadge } from './AppPluginDetails';

/** How often the list is asked for again while one of the app's plugins installs itself. */
const PREPARING_POLL_MS = 3000;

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
  const { updateSettingWithScope } = useSettings();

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

  // An install (Serena's, at the first start) finishes on its own: the row follows it.
  const preparing = list?.plugins.some(plugin => plugin.readiness?.state === 'preparing') ?? false;
  useEffect(() => {
    if (!isConnected || !preparing) return;
    const timer = window.setInterval(() => {
      void send<NativePluginList>(MessageType.GET_NATIVE_PLUGINS, {}).then(setList, () => undefined);
    }, PREPARING_POLL_MS);
    return () => window.clearInterval(timer);
  }, [isConnected, preparing, send]);

  // Ponytail's level is read from the global file only, so it is saved there whatever tab is open.
  const setLevel = async (level: string) => {
    setError('');
    try {
      await updateSettingWithScope(SettingKey.PONYTAIL_MODE, level as SettingsState[SettingKey.PONYTAIL_MODE], 'global', { throwOnError: true });
      await apply(MessageType.GET_NATIVE_PLUGINS, {});
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    }
  };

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
            <ReadinessBadge plugin={plugin} />
            {fromApp && <span className="ms-2 rounded border border-border-default px-1.5 py-0.5 text-xs text-text-secondary">{t('plugins.fromApp')}</span>}
          </p>
          {description && <p className="m-0 text-xs text-text-secondary">{description}</p>}
        </div>
        {plugin.state !== 'broken' && <ToggleSwitch checked={plugin.state === 'on'} disabled={busy}
          ariaLabel={plugin.name}
          onChange={enabled => { void apply(MessageType.SET_NATIVE_PLUGIN_ENABLED, { name: plugin.name, enabled, sha256: plugin.sha256 }); }} />}
        {!fromApp && <Button variant="line" disabled={busy}
          onClick={() => { void apply(MessageType.DELETE_NATIVE_PLUGIN, { name: plugin.name }); }}>
          {t('plugins.delete')}
        </Button>}
      </div>
      {plugin.problem && <p className="m-0 text-sm text-state-warning-fg">{plugin.problem}</p>}
      {fromApp && <AppPluginDetails plugin={plugin} busy={busy} apply={apply} setLevel={setLevel} />}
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
          : <Button variant="line" disabled={busy}
            onClick={() => { void apply(MessageType.ENABLE_NATIVE_PLUGIN_HOOKS, { name: plugin.name, sha256: plugin.sha256 }); }}>
            {t('plugins.enableHooks')}
          </Button>)}
      </div>}
      {Boolean(plugin.servers?.length) && <div>
        <p className="m-0 text-xs text-text-secondary">{t(fromApp ? 'plugins.appServers' : 'plugins.servers')}</p>
        <ul className="m-0 list-none p-0">
          {plugin.servers?.map(server => <li key={server.name} className="break-all text-xs text-text-primary">
            <span dir="ltr" className="font-mono">{server.name}{server.config ? ` · ${server.config.command ?? server.config.url ?? ''}` : ''}</span>
            {server.online && <span className="text-text-tertiary"> · {t('plugins.online')}</span>}
            {Boolean(server.when?.length) && <span className="text-text-tertiary"> · {t('plugins.onlyIn', { files: server.when?.join(', ') })}</span>}
          </li>)}
        </ul>
      </div>}
    </li>
    );
  };

  const plugins = list?.plugins ?? [];
  return (
    <SettingSection
      title={t('plugins.title')}
      titleBadge={<AppliesTo agents="builtIn" hint={t('appliesTo.pluginsHint')} />}
      description={t('plugins.description')}
      titleAction={<div className="flex gap-2">
        <Button variant="line" disabled={!isConnected || busy}
          onClick={() => { void apply(MessageType.CHECK_NATIVE_PLUGINS, {}); }}>
          {t('plugins.checkAgain')}
        </Button>
        <Button variant="line" disabled={!isConnected || busy}
          onClick={() => { void apply(MessageType.INSTALL_NATIVE_PLUGIN, {}); }}>
          {t('plugins.install')}
        </Button>
        <Button variant="line" disabled={!isConnected} onClick={() => { void openFolder(); }}>
          {t('plugins.openFolder')}
        </Button>
      </div>}
    >
      {error && <p role="alert" className="pb-2 text-sm text-state-error-fg">{error}</p>}
      {list?.notice && <p className="pb-2 text-sm text-state-warning-fg">{t('plugins.choicesBroken', { reason: list.notice })}</p>}
      {isConnected && list && plugins.length === 0 && <p className="py-2 text-sm text-text-secondary">{t('plugins.empty')}</p>}
      {plugins.length > 0 && <ul className="m-0 list-none divide-y divide-border-default p-0">{plugins.map(row)}</ul>}
    </SettingSection>
  );
}
