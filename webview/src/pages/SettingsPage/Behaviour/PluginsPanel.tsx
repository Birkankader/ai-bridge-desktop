import { useCallback, useEffect, useState } from 'react';
import { useBridge } from '@/hooks/useBridge';
import { MessageType, type NativePlugin, type NativePluginList } from '@/shared';
import { useTranslation } from '@/i18n';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import {
  AppliesTo, Detail, DetailList, ItemNotice, NameChips, SettingListGroup, SettingSection, StatusChip,
} from '../common';
import { Button } from '@/components/Button';
import { useSettings } from '@/contexts/SettingsContext';
import { SettingKey, type SettingsState } from '@/types/settings';
import { AppPluginDetails, ReadinessBadge, ReadinessNotice, type Apply } from './AppPluginDetails';
import { HookCommand, HookEvent, HookTools } from './hookText';

/** How often the list is asked for again while one of the app's plugins installs itself. */
const PREPARING_POLL_MS = 3000;

/**
 * Plugins: folders of commands, skills, agents, command hooks and MCP servers under the app's own
 * data folder. Each is off until enabled here, for the exact contents shown; a changed folder is off
 * again. Its hooks and its servers each need the same further step as the user's own.
 *
 * The plugins the app ships are listed first, in a group of their own. They are on until turned off
 * and cannot be deleted.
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

  const plugins = list?.plugins ?? [];
  const fromApp = plugins.filter(plugin => plugin.source === 'app');
  const theirs = plugins.filter(plugin => plugin.source !== 'app');
  const items = (group: NativePlugin[]) => (
    <ul className="m-0 mt-1 list-none divide-y divide-border-subtle p-0">
      {group.map(plugin => <PluginItem key={plugin.name} plugin={plugin} busy={busy} apply={apply} setLevel={setLevel} />)}
    </ul>
  );
  return (
    <SettingSection
      title={t('plugins.title')}
      titleBadge={<AppliesTo agents="builtIn" hint={t('appliesTo.pluginsHint')} />}
      description={t('plugins.description')}
      titleAction={<div className="flex flex-wrap justify-end gap-2">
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
      {error && <p role="alert" className="m-0 pb-3 text-body text-state-error-fg">{error}</p>}
      {list?.notice && <p className="m-0 pb-3 text-body text-state-warning-fg">{t('plugins.choicesBroken', { reason: list.notice })}</p>}
      {isConnected && list && plugins.length === 0 && <p className="m-0 pb-4 text-body text-text-secondary">{t('plugins.empty')}</p>}
      <div className="pb-2">
        {fromApp.length > 0 && <SettingListGroup title={t('plugins.groupApp')}>{items(fromApp)}</SettingListGroup>}
        {theirs.length > 0 && <SettingListGroup title={t('plugins.groupUser')}>{items(theirs)}</SettingListGroup>}
      </div>
    </SettingSection>
  );
}

/**
 * One plugin: its name, version and state on one line with its switch, what it is for, anything
 * that needs the reader, then what it brings, needs and comes from as label and value.
 */
function PluginItem({ plugin, busy, apply, setLevel }: {
  plugin: NativePlugin; busy: boolean; apply: Apply; setLevel: (level: string) => Promise<void>;
}) {
  const { t } = useTranslation('settings');
  // The app's own: compiled in, so there is nothing to delete and no contents to confirm.
  const fromApp = plugin.source === 'app';
  const description = fromApp
    ? t(`plugins.app.${plugin.name}`, { defaultValue: plugin.description ?? '' })
    : plugin.description;
  const hooks = plugin.hooks ?? [];
  const servers = plugin.servers ?? [];
  return (
    <li className="py-4" data-plugin={plugin.name}>
      <div className="flex items-start gap-4">
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
            <h4 className="m-0 text-title font-medium text-text-primary">{plugin.name}</h4>
            {plugin.version && <span dir="ltr" className="font-mono text-caption text-text-tertiary">{plugin.version}</span>}
            <ReadinessBadge plugin={plugin} />
            {plugin.state === 'broken' && <StatusChip tone="error">{t('plugins.stateBroken')}</StatusChip>}
          </div>
          {description && <p className="m-0 mt-1 text-body leading-relaxed text-text-secondary">{description}</p>}
          {plugin.state === 'changed' && <ItemNotice tone="warning">{t('plugins.stateChanged')}</ItemNotice>}
          {plugin.problem && <ItemNotice tone="warning">{plugin.problem}</ItemNotice>}
          {fromApp && <ReadinessNotice plugin={plugin} />}
          {plugin.installNotes?.map((note, index) => <ItemNotice key={index} tone="warning">{note}</ItemNotice>)}
        </div>
        <div className="flex shrink-0 items-center gap-3 pt-0.5">
          {!fromApp && <Button variant="line" size="sm" disabled={busy}
            onClick={() => { void apply(MessageType.DELETE_NATIVE_PLUGIN, { name: plugin.name }); }}>
            {t('plugins.delete')}
          </Button>}
          {plugin.state !== 'broken' && <ToggleSwitch checked={plugin.state === 'on'} disabled={busy}
            ariaLabel={plugin.name}
            onChange={enabled => { void apply(MessageType.SET_NATIVE_PLUGIN_ENABLED, { name: plugin.name, enabled, sha256: plugin.sha256 }); }} />}
        </div>
      </div>
      <DetailList>
        {Boolean(plugin.skills?.length) && <Detail label={t('plugins.skills')}><NameChips names={plugin.skills!} /></Detail>}
        {Boolean(plugin.commands?.length) && <Detail label={t('plugins.commands')}><NameChips names={plugin.commands!} /></Detail>}
        {Boolean(plugin.agents?.length) && <Detail label={t('plugins.agents')}><NameChips names={plugin.agents!} /></Detail>}
        {hooks.length > 0 && <Detail label={t('plugins.hooks')}>
          <ul className="m-0 list-none space-y-1.5 p-0">
            {hooks.map((hook, index) => <li key={index}>
              <span className="flex flex-wrap items-baseline gap-x-2 gap-y-0.5">
                <HookEvent event={hook.event} /><HookCommand command={hook.command} />
              </span>
              <HookTools matcher={hook.matcher} />
            </li>)}
          </ul>
          <p className="m-0 mt-2 text-caption text-text-tertiary">{t('plugins.hooksNote')}</p>
          {plugin.state === 'on' && (plugin.hooksEnabled
            ? <p className="m-0 text-caption text-state-success-fg">{t('plugins.hooksEnabled')}</p>
            : <Button variant="line" size="sm" className="mt-2" disabled={busy}
              onClick={() => { void apply(MessageType.ENABLE_NATIVE_PLUGIN_HOOKS, { name: plugin.name, sha256: plugin.sha256 }); }}>
              {t('plugins.enableHooks')}
            </Button>)}
        </Detail>}
        {servers.length > 0 && <Detail label={t('plugins.servers')} hint={fromApp ? t('plugins.appServers') : undefined}>
          <ul className="m-0 list-none space-y-1 p-0">
            {servers.map(server => <li key={server.name} className="flex flex-wrap items-center gap-x-2 gap-y-1">
              <code dir="ltr" className="break-all font-mono text-label text-text-primary">{server.name}</code>
              {server.config && (server.config.command ?? server.config.url) && <code dir="ltr"
                className="break-all font-mono text-caption text-text-tertiary">{server.config.command ?? server.config.url}</code>}
              {server.online && <StatusChip tone="neutral">{t('plugins.online')}</StatusChip>}
              {Boolean(server.when?.length) && <span className="text-caption text-text-tertiary">
                {t('plugins.onlyIn', { files: server.when?.join(', ') })}</span>}
            </li>)}
          </ul>
          {!fromApp && <p className="m-0 mt-1 text-caption text-text-tertiary">{t('plugins.serversNote')}</p>}
        </Detail>}
        {fromApp && <AppPluginDetails plugin={plugin} busy={busy} apply={apply} setLevel={setLevel} />}
      </DetailList>
    </li>
  );
}
