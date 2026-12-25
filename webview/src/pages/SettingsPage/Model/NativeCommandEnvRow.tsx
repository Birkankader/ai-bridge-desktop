import { useEffect, useState } from 'react';
import { useTranslation } from '@/i18n';
import { SettingRow, SettingSaveStatus } from '../common';
import { perProfile, useShownProfile } from './useShownProfile';
import { useProviderSave } from './useProviderSave';

const NAME = /^[A-Za-z0-9_]+$/;

/** Names only; values stay in the app's environment and are never stored or shown here. */
export const NativeCommandEnvRow = perProfile(function NativeCommandEnvRow() {
  const { t } = useTranslation('settings');
  const { data } = useShownProfile();
  const save = useProviderSave();
  const [draft, setDraft] = useState('');
  const [error, setError] = useState(false);
  useEffect(() => { setDraft((data?.commandEnv ?? []).join(', ')); }, [data?.commandEnv]);
  const commit = () => {
    const names = draft.split(',').map(name => name.trim()).filter(Boolean);
    const unique = new Set(names.map(name => name.toUpperCase()));
    if (names.length > 32 || unique.size !== names.length
      || !names.every(name => name.length <= 128 && NAME.test(name))) {
      setError(true);
      return;
    }
    setError(false);
    if (names.join(',') === (data?.commandEnv ?? []).join(',')) return;
    void save.save({ commandEnv: names });
  };
  return <SettingRow stacked label={t('native.commandEnv')} description={t('native.commandEnvDescription')}>
    <div className="w-full">
      <input aria-label={t('native.commandEnv')} value={draft} placeholder={t('native.commandEnvPlaceholder')}
        className="w-full rounded border border-border-control bg-surface-overlay px-3 py-1.5 text-sm"
        onChange={event => { setDraft(event.target.value); setError(false); }}
        onBlur={commit}
        onKeyDown={event => { if (event.key === 'Enter') commit(); }} />
      {error && <p role="alert" className="text-xs text-state-error-fg">{t('native.commandEnvError')}</p>}
      <SettingSaveStatus state={save.state} detail={save.detail} label={t('native.commandEnv')} onRetry={save.retry} />
    </div>
  </SettingRow>;
});
