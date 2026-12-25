import type { ComponentType } from 'react';
import { useTranslation } from '@/i18n';
import { useShownProfile } from './useShownProfile';

/** The heading of another box of a profile's rows. It names the profile while that is not the active one. */
const boxTitle = (title: string): ComponentType => function ProfileBoxTitle() {
  const { t } = useTranslation('settings');
  const { editing } = useShownProfile();
  return <>{editing ? `${t(title)} — ${editing.name}` : t(title)}</>;
};

export const HelperModelsTitle = boxTitle('native.helperModelsTitle');
export const CapabilitiesTitle = boxTitle('native.capabilitiesTitle');
