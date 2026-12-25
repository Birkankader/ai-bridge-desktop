import { useEffect, useRef, useSyncExternalStore, type ComponentType } from 'react';
import { useTranslation } from '@/i18n';
import type { NativeProviderFile } from '@/shared';
import { letGoOfField } from '../common/letGoOfField';
import { useNativeProvider, type NativeProviderPatch } from './useNativeProvider';

/**
 * The profile the rows of Agents & models show: the active one, or another one the user chose to
 * edit in the profile list. The choice is this window's and lasts as long as the list is on the page,
 * so a page opened later shows the active profile again. A search only covers the page, so a row it
 * finds is the chosen profile's too and says so.
 */
let edited: string | null = null;
const listeners = new Set<() => void>();

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => { listeners.delete(listener); };
}
const current = () => edited;

function show(profileId: string | null) {
  if (profileId === edited) return;
  edited = profileId;
  for (const listener of listeners) listener();
}

/** Shows another profile in the rows, without making it the active one; `null` shows the active one. */
export function editProfile(profileId: string | null) {
  // The rows are drawn anew for it.
  letGoOfField();
  show(profileId);
}

let lists = 0;

/**
 * Called by the profile list: once it has left the screen, whatever shows a profile next starts from
 * the active one. React may take an effect back and run it again at once (StrictMode does), which is
 * no leaving, so the choice ends only when no list is there a moment later.
 */
export function useProfileEditEnds() {
  useEffect(() => {
    lists += 1;
    return () => {
      lists -= 1;
      queueMicrotask(() => { if (lists === 0) show(null); });
    };
  }, []);
}

/** The profile chosen in the list, `null` for the active one. */
export const useEditedProfileId = () => useSyncExternalStore(subscribe, current);

/**
 * The provider as a profile's own rows read and save it: `useNativeProvider` with the shown profile
 * in place of the active one. `editing` is that profile while it is not the active one.
 */
export function useShownProfile() {
  const provider = useNativeProvider();
  const id = useEditedProfileId();
  const file = provider.data;
  const editing = id === null || id === file?.activeProfileId
    ? undefined
    : file?.profiles.find((profile) => profile.id === id);
  if (!file || !editing) return { ...provider, editing: undefined };
  // Its own fields alone: one it has no value for must not show the active profile's.
  const data: NativeProviderFile = {
    ...editing, activeProfileId: file.activeProfileId, profiles: file.profiles, defaultEndpoint: file.defaultEndpoint,
  };
  return {
    ...provider,
    data,
    editing,
    update: (patch: NativeProviderPatch) => provider.update({ profileId: editing.id, ...patch }),
    test: () => provider.test(editing.id),
  };
}

/**
 * A row of the shown profile, drawn anew when another one is shown, by an edit or by making it the
 * active one: a draft, an error, "Saved" and the patch a failed save would send again belong to the
 * profile they were made for. The first answer of the core is no such change.
 */
export function perProfile(Row: ComponentType): ComponentType {
  return function ProfileRow() {
    const { t } = useTranslation('settings');
    const { data, editing } = useShownProfile();
    const shown = editing?.id ?? data?.activeProfileId;
    const first = useRef(shown);
    first.current ??= shown;
    return (
      <>
        {/* Only where no heading names the profile: see its style. */}
        {editing && <p className="workbench-setting-profile m-0">{t('native.profilesEditing')}: {editing.name}</p>}
        <Row key={shown === first.current ? 'first' : shown} />
      </>
    );
  };
}
