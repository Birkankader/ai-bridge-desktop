import { useEffect, useState } from 'react';
import { useBridge } from '@/hooks/useBridge';
import { useTranslation } from '@/i18n';
import { MessageType, type NativeProviderOAuth } from '@/shared';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { SettingRow, SettingSaveStatus } from '../common';
import { perProfile, useShownProfile } from './useShownProfile';
import { useProviderSave } from './useProviderSave';
import { Button } from '@/components/Button';

const FIELD = 'min-w-0 w-full rounded border border-border-control bg-surface-overlay px-3 py-1.5 text-sm';

const FIELDS = [
  ['authorizationUrl', 'native.signIn.authorizationUrl'],
  ['tokenUrl', 'native.signIn.tokenUrl'],
  ['deviceAuthorizationUrl', 'native.signIn.deviceAuthorizationUrl'],
  ['clientId', 'native.signIn.clientId'],
  ['scopes', 'native.signIn.scopes'],
] as const;

interface DeviceCode {
  userCode: string;
  verificationUri: string;
}

/**
 * Sign-in with the issuer details of the user's own OAuth client, instead of an API key. There is
 * no client secret to enter and no vendor's client id to borrow; the tokens never reach this page.
 */
export const NativeSignInRow = perProfile(function NativeSignInRow() {
  const { t } = useTranslation('settings');
  const { subscribe } = useBridge();
  const { data, signIn, cancelSignIn, signOut, refresh } = useShownProfile();
  const save = useProviderSave();
  const [draft, setDraft] = useState<NativeProviderOAuth>({});
  const [waiting, setWaiting] = useState(false);
  const [device, setDevice] = useState<DeviceCode | null>(null);
  const [error, setError] = useState('');
  const profileId = data?.id ?? '';
  const signsIn = data?.credentialSource === 'oauth';
  const saved = data?.oauth;

  useEffect(() => {
    setDraft(saved ?? {});
  }, [saved, profileId]);

  useEffect(() => subscribe(MessageType.NATIVE_PROVIDER_SIGN_IN_FINISHED, message => {
    // The list above says which profile has a credential, so another profile's answer counts too.
    void refresh();
    const finished = (message.payload ?? {}) as { profileId?: string; status?: string; error?: string };
    if (finished.profileId !== profileId) return;
    setWaiting(false);
    setDevice(null);
    setError(finished.status === 'failed' ? finished.error ?? '' : '');
  }), [subscribe, profileId, refresh]);

  const start = async (flow: 'browser' | 'device') => {
    setWaiting(true);
    setDevice(null);
    setError('');
    try {
      const answer = await signIn(profileId, flow);
      if (answer.userCode) setDevice({ userCode: answer.userCode, verificationUri: answer.verificationUri ?? '' });
    } catch (caught) {
      setWaiting(false);
      setError(caught instanceof Error ? caught.message : String(caught));
    }
  };
  const act = async (action: () => Promise<unknown>) => {
    setWaiting(false);
    setDevice(null);
    setError('');
    try {
      await action();
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    }
  };

  const edited = FIELDS.some(([key]) => (draft[key] ?? '') !== (saved?.[key] ?? ''));
  const complete = Boolean(saved?.tokenUrl && saved.clientId);
  return <SettingRow stacked label={t('native.signIn.label')} description={t('native.signIn.description')}>
    <div className="w-full space-y-2">
      <div className="flex items-center gap-2">
        <ToggleSwitch checked={signsIn} ariaLabel={t('native.signIn.use')} disabled={!data}
          onChange={checked => { void save.save({ credentialSource: checked ? 'oauth' : 'stored' }); }} />
        <span className="text-sm text-text-secondary">{t('native.signIn.use')}</span>
      </div>
      {signsIn && <>
        {FIELDS.map(([key, label]) => <label key={key} className="block text-xs text-text-secondary">
          {t(label)}
          <input type="text" dir="ltr" aria-label={t(label)} className={FIELD} value={draft[key] ?? ''}
            onChange={event => setDraft(current => ({ ...current, [key]: event.target.value }))}
            onBlur={() => { if (edited) void save.save({ oauth: draft }); }} />
        </label>)}
        <p role="status" className="m-0 text-xs text-text-tertiary">
          {data?.hasApiKey ? t('native.signIn.signedIn') : t('native.signIn.notSignedIn')}</p>
        <div className="flex flex-wrap gap-2">
          {saved?.authorizationUrl && <Button variant="line" size="sm" disabled={waiting || !complete || edited} onClick={() => { void start('browser'); }}>{t('native.signIn.browser')}</Button>}
          {saved?.deviceAuthorizationUrl && <Button variant="line" size="sm" disabled={waiting || !complete || edited} onClick={() => { void start('device'); }}>{t('native.signIn.device')}</Button>}
          {waiting && <Button variant="line" size="sm"
            onClick={() => { void act(() => cancelSignIn(profileId)); }}>{t('native.signIn.cancel')}</Button>}
          {data?.hasApiKey && !waiting && <Button variant="line" size="sm"
            onClick={() => { void act(() => signOut(profileId)); }}>{t('native.signIn.signOut')}</Button>}
        </div>
        {waiting && <p className="m-0 text-xs text-text-tertiary">{t('native.signIn.waiting')}</p>}
        {device && <p className="m-0 text-xs text-text-secondary">
          {t('native.signIn.deviceCode', { uri: device.verificationUri })}{' '}
          <code dir="ltr" className="font-mono text-sm text-text-primary">{device.userCode}</code></p>}
        {error && <p role="alert" className="m-0 text-xs text-state-error-fg">{error}</p>}
      </>}
      <SettingSaveStatus state={save.state} detail={save.detail} label={t('native.signIn.label')} onRetry={save.retry} />
    </div>
  </SettingRow>;
});
