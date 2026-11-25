import { PageHeader } from '@/components/AppShell/PageHeader';
import { useTranslation } from '@/i18n';
import type { SettingsCategory } from './catalog';

/**
 * The content column's own header, the shell's PageHeader with the page's
 * name. The rail next to it is the settings navigation, so there is no logo,
 * breadcrumb or close button here; Back to chat lives at the top of the rail.
 * The name starts where every other page's does, not over the settings'
 * centred column: with the window controls at the row's end that column was
 * never where the form's is.
 */
export function SettingsHeader({ category }: { category: SettingsCategory }) {
  const { t } = useTranslation('settings');
  return <PageHeader title={t(category.label)} />;
}
