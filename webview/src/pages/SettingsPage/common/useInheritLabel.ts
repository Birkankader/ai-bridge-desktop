import { useTranslation } from '@/i18n';

/**
 * What a project's row calls following all projects. While the project does, the words name the value
 * that gives it: the list shows "Same as all projects: Dark" instead of leaving the user to look it up
 * on the other tab. Once the project has a value of its own, the app no longer knows the general one.
 */
export function useInheritLabel() {
  const { t } = useTranslation('settings');
  return (follows: boolean, value: string) => (follows ? t('scope.inheritValue', { value }) : t('scope.inherit'));
}
