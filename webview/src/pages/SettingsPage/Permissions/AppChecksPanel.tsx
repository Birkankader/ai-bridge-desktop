import { useCallback, useEffect, useState } from 'react';
import { useBridge } from '@/hooks/useBridge';
import { MessageType, type NativeHookList } from '@/shared';
import { useTranslation } from '@/i18n';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { ItemNotice, SettingRow, SettingSection } from '../common';

/**
 * The checks compiled into the app (`native/hooks/builtin.rs`), each on until the user turns it off:
 * they ask before some actions of the built-in agent, or refuse them, also in the mode that asks
 * nothing. The core keeps them with the hooks; a person looks for them among the permissions.
 */
export function AppChecksPanel() {
  const { t } = useTranslation('settings');
  const { send, isConnected } = useBridge();
  const [list, setList] = useState<NativeHookList | null>(null);
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);

  // Reading and switching both answer with the whole list.
  const ask = useCallback(async (messageType: MessageType, payload: Record<string, unknown>) => {
    setBusy(true);
    setError('');
    try {
      setList(await send<NativeHookList>(messageType, payload));
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setBusy(false);
    }
  }, [send]);

  useEffect(() => {
    if (isConnected) void ask(MessageType.GET_NATIVE_HOOKS, {});
  }, [ask, isConnected]);

  return (
    <SettingSection title={t('appChecks.title')} description={t('appChecks.description')}>
      {error && <p role="alert" className="m-0 py-3 text-body text-state-error-fg">{error}</p>}
      {list?.appHooksNotice && <ItemNotice tone="warning">{list.appHooksNotice}</ItemNotice>}
      {(list?.appHooks ?? []).map(check => {
        // A check newer than this window's texts is shown in the core's own words.
        const title = t(`hooks.app.${check.id}.title`, { defaultValue: check.title });
        return (
          <SettingRow key={check.id} label={title}
            description={t(`hooks.app.${check.id}.description`, { defaultValue: check.description })}>
            {/* Not disabled while it saves: a disabled switch lets go of the keyboard's focus. */}
            <ToggleSwitch checked={check.enabled} ariaLabel={title}
              onChange={enabled => { if (!busy) void ask(MessageType.SET_NATIVE_APP_HOOK_ENABLED, { id: check.id, enabled }); }} />
          </SettingRow>
        );
      })}
    </SettingSection>
  );
}
