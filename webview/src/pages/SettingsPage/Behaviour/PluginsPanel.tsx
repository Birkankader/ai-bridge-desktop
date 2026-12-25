import { useCallback, useEffect, useRef, useState } from 'react';
import { useBridge } from '@/hooks/useBridge';
import { MessageType, type NativePlugin, type NativePluginList } from '@/shared';
import { useTranslation } from '@/i18n';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import {
  AppliesTo, Detail, DetailList, ItemFold, ItemNotice, NameChips, SettingListGroup, SettingSection, StatusChip,
} from '../common';
import { Button } from '@/components/Button';
import { useSettings } from '@/contexts/SettingsContext';
import { SettingKey, type SettingsState } from '@/types/settings';
import { AppPluginDetails, ReadinessBadge, ReadinessNotice, useAppPluginSummary, type Apply } from './AppPluginDetails';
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
      {/* As tall as the window until the list is read, or the box under this one shows and jumps away. */}
      <div className={list || error ? 'pb-2' : 'min-h-screen'}>
        {fromApp.length > 0 && <SettingListGroup title={t('plugins.groupApp')}>{items(fromApp)}</SettingListGroup>}
        {theirs.length > 0 && <SettingListGroup title={t('plugins.groupUser')}>{items(theirs)}</SettingListGroup>}
      </div>
    </SettingSection>
  );
}

/**
 * One plugin: its name, version and state on one line with its switch, what it is for and anything
 * that needs the reader. What it brings, needs and comes from is behind one line that says so.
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
  const { skills = [], commands = [], agents = [], hooks = [], servers = [] } = plugin;
  // The commands a plugin of the user's runs and the servers it brings are what they agree to, so
  // these stay in sight until it is on and its hooks are allowed. Its servers stay until they are on
  // too: the note under them is what says where to turn them on.
  const agreed = fromApp || (plugin.state === 'on' && (hooks.length === 0 || plugin.hooksEnabled === true));
  const hooksInside = agreed && hooks.length > 0;
  const serversInside = agreed && servers.length > 0 && (fromApp || servers.every(server => server.enabled));
  // While this item saves, its own switch and button stay enabled: a disabled one lets go of the
  // keyboard's focus.
  const [saving, setSaving] = useState(false);
  const save: Apply = async (messageType, payload) => {
    if (busy) return;
    setSaving(true);
    await apply(messageType, payload);
    setSaving(false);
  };
  const locked = busy && !saving;
  // Allowing the hooks takes the pressed button into the closed line, and the focus goes there with it.
  const item = useRef<HTMLLIElement>(null);
  const hadHooksInside = useRef(hooksInside);
  useEffect(() => {
    if (hooksInside && !hadHooksInside.current && document.activeElement === document.body) {
      item.current?.querySelector<HTMLElement>('[aria-expanded]')?.focus();
    }
    hadHooksInside.current = hooksInside;
  }, [hooksInside]);
  const appInside = useAppPluginSummary(plugin);
  const inside = [
    skills.length > 0 && t('plugins.inside.skills', { count: skills.length }),
    commands.length > 0 && t('plugins.inside.commands', { count: commands.length }),
    agents.length > 0 && t('plugins.inside.agents', { count: agents.length }),
    hooksInside && t('plugins.inside.hooks', { count: hooks.length }),
    serversInside && t('plugins.inside.servers', { count: servers.length }),
    ...appInside,
  ].filter(Boolean).join(' · ');
  return (
    <li ref={item} className="py-3" data-plugin={plugin.name}>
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
          {!fromApp && <Button variant="line" size="sm" disabled={busy} aria-label={`${t('plugins.delete')}: ${plugin.name}`}
            onClick={() => { void apply(MessageType.DELETE_NATIVE_PLUGIN, { name: plugin.name }); }}>
            {t('plugins.delete')}
          </Button>}
          {plugin.state !== 'broken' && <ToggleSwitch checked={plugin.state === 'on'} disabled={locked}
            ariaLabel={plugin.name}
            onChange={enabled => { void save(MessageType.SET_NATIVE_PLUGIN_ENABLED, { name: plugin.name, enabled, sha256: plugin.sha256 }); }} />}
        </div>
      </div>
      <DetailList>
        {fromApp && <AppPluginDetails lacking plugin={plugin} busy={busy} apply={apply} setLevel={setLevel} />}
        {!hooksInside && <PluginHooks plugin={plugin} busy={locked} apply={save} />}
        {!serversInside && <PluginServers plugin={plugin} />}
      </DetailList>
      {inside && <ItemFold summary={<span className="min-w-0 text-label text-text-secondary">
        <span className="sr-only">{plugin.name}: </span>{inside}
      </span>}>
        <DetailList>
          {skills.length > 0 && <Detail label={t('plugins.skills')}><NameChips names={skills} /></Detail>}
          {commands.length > 0 && <Detail label={t('plugins.commands')}><NameChips names={commands} /></Detail>}
          {agents.length > 0 && <Detail label={t('plugins.agents')}><NameChips names={agents} /></Detail>}
          {hooksInside && <PluginHooks plugin={plugin} busy={locked} apply={save} />}
          {serversInside && <PluginServers plugin={plugin} />}
          {fromApp && <AppPluginDetails plugin={plugin} busy={busy} apply={apply} setLevel={setLevel} />}
        </DetailList>
      </ItemFold>}
    </li>
  );
}

/** The commands a plugin runs by itself, and the user's own yes to them. */
function PluginHooks({ plugin, busy, apply }: { plugin: NativePlugin; busy: boolean; apply: Apply }) {
  const { t } = useTranslation('settings');
  if (!plugin.hooks?.length) return null;
  return <Detail label={t('plugins.hooks')}>
    <ul className="m-0 list-none space-y-1.5 p-0">
      {plugin.hooks.map((hook, index) => <li key={index}>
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
  </Detail>;
}

/** The MCP servers a plugin brings. The user's own plugins' start only once turned on where all servers are. */
function PluginServers({ plugin }: { plugin: NativePlugin }) {
  const { t } = useTranslation('settings');
  if (!plugin.servers?.length) return null;
  const fromApp = plugin.source === 'app';
  return <Detail label={t('plugins.servers')} hint={fromApp ? t('plugins.appServers') : undefined}>
    <ul className="m-0 list-none space-y-1 p-0">
      {plugin.servers.map(server => <li key={server.name} className="flex flex-wrap items-center gap-x-2 gap-y-1">
        <code dir="ltr" className="break-all font-mono text-label text-text-primary">{server.name}</code>
        {server.config && (server.config.command ?? server.config.url) && <code dir="ltr"
          className="break-all font-mono text-caption text-text-tertiary">{server.config.command ?? server.config.url}</code>}
        {server.online && <StatusChip tone="neutral">{t('plugins.online')}</StatusChip>}
        {Boolean(server.when?.length) && <span className="text-caption text-text-tertiary">
          {t('plugins.onlyIn', { files: server.when?.join(', ') })}</span>}
      </li>)}
    </ul>
    {!fromApp && <p className="m-0 mt-1 text-caption text-text-tertiary">{t('plugins.serversNote')}</p>}
  </Detail>;
}
