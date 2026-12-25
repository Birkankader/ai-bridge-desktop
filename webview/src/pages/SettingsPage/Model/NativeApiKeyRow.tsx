import { useState } from 'react';
import { useTranslation } from '@/i18n';
import { SettingRow, SettingSaveStatus } from '../common';
import { perProfile, useShownProfile } from './useShownProfile';
import { useProviderSave } from './useProviderSave';
import { Button } from '@/components/Button';

/**
 * The provider credential. Never shown, only sent: where it really lives is stated in words, and
 * a key already sitting in the provider file can be moved to Windows Credential Manager by one
 * explicit action that only removes it from the file after reading it back.
 */
export const NativeApiKeyRow = perProfile(function NativeApiKeyRow() {
  const { t } = useTranslation('settings');
  const { data, moveKey } = useShownProfile();
  const save = useProviderSave();
  const [draft, setDraft] = useState('');
  const [moving, setMoving] = useState(false);
  const [moveError, setMoveError] = useState('');
  // The typed value is sent and then cleared at once: the field never renders a
  // stored credential, and a failed save offers Retry from memory only.
  const commit = (apiKey: string | null) => {
    setDraft('');
    void save.save({ apiKey });
  };
  const move = async () => {
    if (!data?.id) return;
    setMoving(true);
    setMoveError('');
    try {
      await moveKey(data.id);
    } catch (error) {
      setMoveError(error instanceof Error ? error.message : String(error));
    } finally {
      setMoving(false);
    }
  };
  const location = data?.credentialLocation ?? 'none';
  if (data?.credentialSource === 'oauth') {
    return <SettingRow stacked label={t('native.apiKey')} description={t('native.signIn.noApiKey')}>{null}</SettingRow>;
  }
  return <SettingRow stacked label={t('native.apiKey')} description={data?.hasApiKey ? t('native.apiKeyDescription') : undefined}>
    <div className="w-full space-y-1"><div className="flex gap-2">
      <input type="password" autoComplete="new-password" aria-label={t('native.apiKey')} value={draft}
        placeholder={data?.hasApiKey ? t('native.keyStored') : t('native.keyMissing')}
        className="min-w-0 flex-1 rounded border border-border-control bg-surface-overlay px-3 py-1.5 text-sm"
        onChange={event => setDraft(event.target.value)} onBlur={() => { if (draft) commit(draft); }} />
      <Button variant="line" size="sm" disabled={!data?.hasApiKey} onClick={() => commit(null)}>{t('native.clearKey')}</Button>
    </div>
    {data?.credentialSource === 'environment' ? <p className="text-xs text-text-tertiary">
      {t('native.environmentKey', { variable: data.environmentVariable ?? '' })}</p>
      : data?.hasApiKey ? <p className="text-xs text-text-tertiary">
        {t(`native.credentialLocation.${location}`)}</p> : null}
    {data?.canMoveKeyToStore && <Button variant="line" size="sm" disabled={moving} onClick={() => { void move(); }}>
      {moving ? t('native.movingKey') : t('native.moveKeyToStore')}</Button>}
    {moveError && <p role="alert" className="text-xs text-state-error-fg">{t('native.moveKeyFailed', { error: moveError })}</p>}
    <SettingSaveStatus state={save.state} detail={save.detail} label={t('native.apiKey')} onRetry={save.retry} />
    </div>
  </SettingRow>;
});
