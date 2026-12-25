import { useEffect, useState, type ReactNode } from 'react';
import { useTranslation } from '@/i18n';
import { Button } from '@/components/Button';
import type { NativeProviderProfile } from '@/shared';
import { StatusChip } from '../common';
import { letGoOfField } from '../common/letGoOfField';
import { useNativeProvider } from './useNativeProvider';
import { editProfile, useShownProfile } from './useShownProfile';

/** What an action on a profile answered, under the profile it was for. */
export interface ProfileNote {
  at: string;
  text: string;
  failed: boolean;
}

export function ProfileNoteLine({ note }: { note: ProfileNote }) {
  return (
    <p role={note.failed ? 'alert' : 'status'}
      className={`m-0 mt-1 break-words text-xs ${note.failed ? 'text-state-error-fg' : 'text-text-secondary'}`}>
      {note.text}
    </p>
  );
}

interface ProfileItemProps {
  profile: NativeProviderProfile;
  /** New chats start from it. */
  active: boolean;
  /** The one profile there is: a line with its name, until the user asks to rename or copy it. */
  only: boolean;
  busy: boolean;
  note: ProfileNote | null;
  /** Runs an action and shows under this profile what it answers. */
  run: (at: string, action: () => Promise<string | void>) => void;
  /** After its own buttons. */
  children?: ReactNode;
}

/**
 * One profile of the list. The rows under the list show one of them, and what stands there
 * (address, key, model, the connection test) is not said again on its item.
 */
export function ProfileItem({ profile, active, only, busy, note, run, children }: ProfileItemProps) {
  const { t } = useTranslation('settings');
  const { create, remove, update, test } = useNativeProvider();
  const { editing } = useShownProfile();
  const edited = profile.id === editing?.id;
  const shown = editing ? edited : active;
  const [open, setOpen] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const [name, setName] = useState(profile.name);
  useEffect(() => setName(profile.name), [profile.name]);

  const rename = () => {
    const next = name.trim();
    if (!next) setName(profile.name);
    else if (next !== profile.name) run(profile.id, () => update({ profileId: profile.id, name: next }));
  };

  // A test of a profile without an address or a model only fails: it says what it waits for instead.
  const missing = !profile.endpoint ? t('native.testNeedsEndpoint') : !profile.model ? t('native.testNeedsModel') : undefined;

  return (
    <li className="py-3">
      {/* Named, because every profile has the same buttons. The panel gives it the keyboard when a button goes with its press. */}
      <div role="group" aria-label={profile.name} data-profile={profile.id} tabIndex={-1}
        className="flex flex-wrap items-center justify-between gap-2 outline-none">
        <div className="flex min-w-0 flex-1 basis-56 items-center gap-2">
          {only && !open ? <span className="min-w-0 break-words text-sm text-text-primary">{profile.name}</span> : (
            <input
              aria-label={t('native.profilesRename')}
              value={name}
              autoFocus={only}
              onChange={event => setName(event.target.value)}
              onBlur={rename}
              className="min-w-0 max-w-xs flex-1 rounded border border-border-control bg-surface-overlay px-2 py-1 text-sm text-text-primary"
            />
          )}
          {active && <StatusChip tone="success">{t('native.profilesActive')}</StatusChip>}
          {edited && <StatusChip tone="pending">{t('native.profilesEditing')}</StatusChip>}
        </div>
        <div className="flex flex-wrap items-center gap-2">
          {!active && (
            <Button size="sm" disabled={busy}
              onClick={() => {
                letGoOfField();
                run(profile.id, async () => {
                  await update({ activeProfileId: profile.id });
                  if (edited) editProfile(null);
                });
              }}>
              {t('native.profilesSetActive')}
            </Button>
          )}
          {!(shown && active) && (
            <Button size="sm" onClick={() => editProfile(shown || active ? null : profile.id)}>
              {t(shown ? 'native.done' : 'native.edit')}
            </Button>
          )}
          {!shown && (
            <Button size="sm" disabled={busy || missing !== undefined} title={missing}
              onClick={() => run(profile.id, async () => {
                const answer = await test(profile.id);
                if (answer.status !== 'ok') throw new Error(answer.message);
                return t('native.testPassed');
              })}>
              {t('native.test')}
            </Button>
          )}
          {(!only || open) && (
            <Button size="sm" disabled={busy} title={t('native.profilesDuplicateNote')}
              onClick={() => run(profile.id, async () => {
                const copy = await create(`${profile.name} ${t('native.profilesCopySuffix')}`, profile.id);
                setOpen(false);
                if (copy) editProfile(copy);
              })}>
              {t('native.profilesDuplicate')}
            </Button>
          )}
          {!only && confirming && (
            <Button size="sm" variant="danger" disabled={busy}
              onClick={() => run(profile.id, async () => {
                await remove(profile.id);
                if (edited) editProfile(null);
              })}>
              {t('native.profilesDeleteConfirm')}
            </Button>
          )}
          {/* One button asks and takes it back, so it keeps the keyboard and a double click deletes nothing. */}
          {!only && (
            <Button size="sm" disabled={busy} aria-expanded={confirming} onClick={() => setConfirming(now => !now)}>
              {t(confirming ? 'native.profilesCancel' : 'native.profilesDelete')}
            </Button>
          )}
          {only && (
            <Button size="sm" aria-expanded={open} onClick={() => { letGoOfField(); setOpen(now => !now); }}>
              {t(open ? 'native.done' : 'native.edit')}
            </Button>
          )}
          {children}
        </div>
      </div>
      {!shown && (
        <p className="m-0 mt-1 break-all text-xs text-text-tertiary">
          {[
            t(`native.protocols.${profile.protocol}`),
            profile.model || t('native.profilesNoModel'),
            profile.hasApiKey ? t('native.keyStored') : t('native.keyMissing'),
          ].join(' · ')}
          {profile.endpoint
            ? <span className="block" dir="ltr">{profile.endpoint}</span>
            : <span className="block">{missing}</span>}
        </p>
      )}
      {note && <ProfileNoteLine note={note} />}
    </li>
  );
}
