import { useEffect, useState } from 'react';
import { useTranslation } from '@/i18n';
import { SettingSection } from '../common';
import { useNativeProvider } from './useNativeProvider';

const FOCUS = 'focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus';
const BUTTON = `rounded-md border border-border-default px-2 py-1 text-xs text-text-primary hover:bg-surface-overlay disabled:opacity-60 ${FOCUS}`;

/**
 * The named provider profiles: add, rename, duplicate, delete, choose the one new chats start
 * from, and test one connection. The fields below this panel edit whichever profile is active.
 * A stored credential is never shown here, never duplicated and never copied into a project.
 */
export function NativeProfilesPanel() {
  const { t } = useTranslation('settings');
  const { data, create, remove, update, test } = useNativeProvider();
  const [name, setName] = useState('');
  const [busy, setBusy] = useState<string | null>(null);
  const [confirming, setConfirming] = useState<string | null>(null);
  const [error, setError] = useState('');
  const [message, setMessage] = useState('');
  const [renames, setRenames] = useState<Record<string, string>>({});
  const profiles = data?.profiles ?? [];
  const saved = profiles.map(profile => `${profile.id}\u0000${profile.name}`).join('\n');
  useEffect(() => {
    setRenames(Object.fromEntries(profiles.map(profile => [profile.id, profile.name])));
    // A rename draft follows the saved list only, never a refetch with the same saved names.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [saved]);
  const run = async (id: string, action: () => Promise<void>) => {
    setBusy(id);
    setError('');
    setMessage('');
    try {
      await action();
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : String(failure));
    } finally {
      setBusy(null);
    }
  };
  const add = () => {
    const trimmed = name.trim();
    if (!trimmed) return;
    void run('add', async () => {
      await create(trimmed);
      setName('');
    });
  };
  return (
    <SettingSection title={t('native.profilesTitle')} description={t('native.profilesDescription')}>
      {error && <p role="alert" className="pb-2 text-sm text-state-error-fg">{error}</p>}
      {message && <p role="status" className="pb-2 text-sm text-text-secondary">{message}</p>}
      <ul className="m-0 list-none divide-y divide-border-default p-0">
        {profiles.map(profile => {
          const active = profile.id === data?.activeProfileId;
          return (
            <li key={profile.id} className="flex flex-wrap items-start justify-between gap-2 py-3">
              <div className="min-w-0 flex-1 basis-56">
                <label className="block text-xs text-text-tertiary">
                  {t('native.profilesName')}
                  <input
                    aria-label={t('native.profilesRename')}
                    value={renames[profile.id] ?? profile.name}
                    onChange={event => setRenames(current => ({ ...current, [profile.id]: event.target.value }))}
                    onBlur={() => {
                      const next = (renames[profile.id] ?? '').trim();
                      if (!next || next === profile.name) return;
                      void run(profile.id, () => update({ profileId: profile.id, name: next }).then(() => undefined));
                    }}
                    className="mt-0.5 w-full rounded border border-border-control bg-surface-overlay px-2 py-1 text-sm text-text-primary"
                  />
                </label>
                <p className="m-0 mt-1 break-all text-xs text-text-secondary">
                  {t(`native.protocols.${profile.protocol}`)}
                  {' · '}
                  <span dir="ltr">{profile.model || t('native.profilesNoModel')}</span>
                </p>
                <p className="m-0 break-all text-xs text-text-tertiary" dir="ltr">{profile.endpoint}</p>
                <p className="m-0 text-xs text-text-tertiary">
                  {profile.hasApiKey ? t('native.profilesKeySet') : t('native.profilesKeyMissing')}
                </p>
              </div>
              <div className="flex flex-wrap items-center gap-2">
                {active ? (
                  <span className="rounded-full bg-surface-hover px-2 py-0.5 text-xs text-text-secondary">
                    {t('native.profilesActive')}
                  </span>
                ) : (
                  <button type="button" disabled={busy !== null} className={BUTTON}
                    onClick={() => void run(profile.id, () => update({ activeProfileId: profile.id }).then(() => undefined))}>
                    {t('native.profilesSetActive')}
                  </button>
                )}
                <button type="button" disabled={busy !== null} className={BUTTON}
                  onClick={() => void run(profile.id, async () => {
                    const result = await test(profile.id);
                    setMessage(result.message);
                  })}>
                  {t('native.test')}
                </button>
                <button type="button" disabled={busy !== null} className={BUTTON}
                  onClick={() => void run(profile.id, () => create(`${profile.name} ${t('native.profilesCopySuffix')}`, profile.id).then(() => undefined))}>
                  {t('native.profilesDuplicate')}
                </button>
                {confirming === profile.id ? (
                  <>
                    <button type="button" disabled={busy !== null}
                      className={`${BUTTON} text-state-error-fg`}
                      onClick={() => void run(profile.id, async () => {
                        await remove(profile.id);
                        setConfirming(null);
                      })}>
                      {t('native.profilesDeleteConfirm')}
                    </button>
                    <button type="button" className={BUTTON} onClick={() => setConfirming(null)}>
                      {t('native.profilesCancel')}
                    </button>
                  </>
                ) : (
                  <button type="button" disabled={busy !== null || profiles.length <= 1} className={BUTTON}
                    onClick={() => setConfirming(profile.id)}>
                    {t('native.profilesDelete')}
                  </button>
                )}
              </div>
            </li>
          );
        })}
      </ul>
      <form className="flex flex-wrap items-end gap-2 pt-3"
        onSubmit={event => { event.preventDefault(); add(); }}>
        <label className="min-w-0 flex-1 basis-56 text-xs text-text-tertiary">
          {t('native.profilesNewName')}
          <input value={name} onChange={event => setName(event.target.value)}
            className="mt-0.5 w-full rounded border border-border-control bg-surface-overlay px-2 py-1 text-sm text-text-primary" />
        </label>
        <button type="submit" disabled={busy !== null || !name.trim()} className={BUTTON}>
          {t('native.profilesAdd')}
        </button>
      </form>
      <p className="m-0 pt-2 text-xs text-text-tertiary">{t('native.profilesDuplicateNote')}</p>
    </SettingSection>
  );
}
