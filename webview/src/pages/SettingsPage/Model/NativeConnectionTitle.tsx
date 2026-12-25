import { useEffect, useRef } from 'react';
import { useTranslation } from '@/i18n';
import { Button } from '@/components/Button';
import { editProfile, useEditedProfileId, useShownProfile } from './useShownProfile';

/**
 * The "AI Bridge connection" heading, naming the profile its fields edit: the active one, or the
 * one chosen in the list above, with the way back. Nothing else in the section says which it is.
 */
export function NativeConnectionTitle() {
  const { t } = useTranslation('settings');
  const { data, editing } = useShownProfile();
  const edited = useEditedProfileId();
  const heading = useRef<HTMLSpanElement>(null);
  // Choosing a profile brings its fields up, which a long list leaves below the screen, and the
  // keyboard to them. Going back leaves the page where it is, but the button that was pressed is
  // often gone with the choice, and the keyboard must not be left nowhere.
  const last = useRef(edited);
  useEffect(() => {
    if (last.current === edited) return;
    last.current = edited;
    if (edited) heading.current?.scrollIntoView?.({ block: 'start' });
    if (edited || document.activeElement === document.body) heading.current?.focus({ preventScroll: true });
  }, [edited]);

  const active = data?.profiles.find(profile => profile.id === data.activeProfileId);
  const name = data?.name || active?.name;
  return (
    <span ref={heading} tabIndex={-1} className="block scroll-mt-10 outline-none">
      {editing ? t('native.connectionTitleEditing', { profile: name })
        : name ? t('native.connectionTitleNamed', { profile: name }) : t('native.connectionTitle')}
      {editing && (
        <Button size="sm" className="ms-3 align-middle" onClick={() => editProfile(null)}>
          {t('native.profilesShowActive')}
        </Button>
      )}
    </span>
  );
}
