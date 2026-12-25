import { useEffect, useState } from 'react';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useTranslation } from '@/i18n';
import { isRemotePage } from '@/config/environment';
import { MessageType } from '@/shared';
import { SettingRow } from '../common';

interface StartWithSystem { available: boolean; enabled: boolean }

/** Whether the app starts minimized with Windows, so the shortcut always works. The system keeps the choice. */
export function StartWithSystemRow() {
  const { t } = useTranslation('voice');
  const { send } = useBridgeContext();
  const remote = isRemotePage();
  const [state, setState] = useState<StartWithSystem | null>(null);
  const [problem, setProblem] = useState('');
  const ask = async (type: MessageType, payload = {}) => {
    setProblem('');
    try {
      setState(await send<StartWithSystem>(type, payload));
    } catch (failure) {
      setProblem(failure instanceof Error ? failure.message : String(failure));
    }
  };
  useEffect(() => {
    if (!remote) void ask(MessageType.GET_START_WITH_SYSTEM);
    // eslint-disable-next-line react-hooks/exhaustive-deps -- once, when the page opens
  }, [remote]);
  if (!problem && !state?.available) return null;
  return (
    <SettingRow label={t('settings.startWithSystem')} description={problem ? <span role="alert" className="text-state-error-fg">{problem}</span> : t('settings.startWithSystemHint')}>
      <ToggleSwitch checked={state?.enabled ?? false} ariaLabel={t('settings.startWithSystem')}
        onChange={enabled => void ask(MessageType.SET_START_WITH_SYSTEM, { enabled })} />
    </SettingRow>
  );
}
