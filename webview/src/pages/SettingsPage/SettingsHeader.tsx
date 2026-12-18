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
export function SettingsHeader({ category, query, onClear }: { category: SettingsCategory; query?: string; onClear?: () => void }) {
  const { t } = useTranslation('settings');
  if (query) return (
    <PageHeader title={`${t('search.results')} · ${query}`}>
      <button type="button" onClick={onClear} className="ms-auto shrink-0 rounded px-2 py-1 text-xs text-text-link hover:bg-surface-hover">
        {t('navigation.clear')}
      </button>
    </PageHeader>
  );
  return <PageHeader title={t(category.label)} />;
}
