import { useEffect, useRef, useState } from 'react';
import { useTranslation } from '@/i18n';
import { SettingSection } from '../common';
import { useNativeProvider } from './useNativeProvider';
import { Button } from '@/components/Button';
import { ProfileItem, ProfileNoteLine, type ProfileNote } from './ProfileItem';
import { editProfile, useProfileEditEnds } from './useShownProfile';

/** The note of an add that failed stands under the form, not under a profile. */
const ADD = 'add';

/**
 * The named provider profiles: add, rename, duplicate, delete, choose the one new chats start from,
 * and choose the one the rows below show. With one profile it is one line: those rows already say
 * the rest. A stored credential is never shown here, never duplicated and never copied into a project.
 */
export function NativeProfilesPanel() {
  const { t } = useTranslation('settings');
  const { data, error, dataUpdatedAt, create } = useNativeProvider();
  const [name, setName] = useState('');
  const [adding, setAdding] = useState(false);
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<ProfileNote | null>(null);
  const profiles = data?.profiles ?? [];
  const only = profiles.length === 1;
  useProfileEditEnds();
  // An answer is about the profiles as they were: a test that failed says nothing of a new address.
  useEffect(() => setNote(null), [dataUpdatedAt]);

  // Where the last action was asked for. Its button may be gone with it, or was disabled while it ran,
  // and the keyboard must not be left at the top of the page.
  const list = useRef<HTMLUListElement>(null);
  const addRef = useRef<HTMLButtonElement>(null);
  const asked = useRef<{ at: string; from: Element | null } | null>(null);
  useEffect(() => {
    if (busy || !asked.current) return;
    const { at, from } = asked.current;
    asked.current = null;
    if (document.activeElement !== document.body) return;
    const button = from !== document.body && from?.isConnected ? from as HTMLElement : null;
    const profile = Array.from(list.current?.querySelectorAll<HTMLElement>('[data-profile]') ?? [])
      .find(item => item.dataset.profile === at);
    (button ?? profile ?? addRef.current)?.focus({ preventScroll: true });
  }, [busy]);

  const run = async (at: string, action: () => Promise<string | void>) => {
    asked.current = { at, from: document.activeElement };
    setBusy(true);
    setNote(null);
    try {
      const text = await action();
      if (text) setNote({ at, text, failed: false });
    } catch (failure) {
      setNote({ at, text: failure instanceof Error ? failure.message : String(failure), failed: true });
    } finally {
      setBusy(false);
    }
  };
  // A new profile has no address, key or model yet: its fields are what comes next.
  const add = () => run(ADD, async () => {
    const made = await create(name.trim());
    setName('');
    setAdding(false);
    if (made) editProfile(made);
  });

  const addButton = (
    <Button ref={addRef} size="sm" aria-expanded={adding} disabled={!data} onClick={() => setAdding(now => !now)}>
      {t('native.profilesAdd')}
    </Button>
  );
  return (
    <SettingSection title={t('native.profilesTitle')} description={t('native.profilesDescription')}>
      {!data && error && <p role="alert" className="m-0 pt-3 text-sm text-state-error-fg">{error.message}</p>}
      <ul ref={list} className="m-0 list-none divide-y divide-border-default p-0">
        {profiles.map(profile => (
          <ProfileItem key={profile.id} profile={profile} active={profile.id === data?.activeProfileId}
            only={only} busy={busy} note={note?.at === profile.id ? note : null} run={(at, action) => void run(at, action)}>
            {only && addButton}
          </ProfileItem>
        ))}
      </ul>
      {!only && <div className="py-3">{addButton}</div>}
      {adding && (
        <form className="flex flex-wrap items-end gap-2 pb-3"
          onSubmit={event => { event.preventDefault(); if (name.trim() && !busy) void add(); }}>
          <label className="min-w-0 flex-1 basis-56 text-xs text-text-tertiary">
            {t('native.profilesNewName')}
            <input value={name} autoFocus onChange={event => setName(event.target.value)}
              className="mt-0.5 w-full rounded border border-border-control bg-surface-overlay px-2 py-1 text-sm text-text-primary" />
          </label>
          <Button size="sm" type="submit" disabled={busy || !name.trim()}>{t('native.profilesAddSubmit')}</Button>
        </form>
      )}
      {note?.at === ADD && <ProfileNoteLine note={note} />}
    </SettingSection>
  );
}
