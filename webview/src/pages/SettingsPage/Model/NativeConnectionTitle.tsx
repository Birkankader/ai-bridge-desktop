import { useTranslation } from '@/i18n';
import { useNativeProvider } from './useNativeProvider';

/**
 * The "AI Bridge connection" heading, naming the profile its fields edit. Those fields are the
 * active profile's, and nothing else in the section says so; the list above only marks which one
 * new chats start from.
 */
export function NativeConnectionTitle() {
  const { t } = useTranslation('settings');
  const { data } = useNativeProvider();
  const active = data?.profiles.find(profile => profile.id === data.activeProfileId);
  const name = data?.name || active?.name;
  return <>{name ? t('native.connectionTitleNamed', { profile: name }) : t('native.connectionTitle')}</>;
}
