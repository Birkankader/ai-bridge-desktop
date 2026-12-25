import { PageHeader } from '@/components/AppShell/PageHeader';
import { useTranslation } from '@/i18n';
import type { SettingsCategory } from './catalog';
import { focusSettingsContent } from './SettingsSearch';

/**
 * The content column's own header, the shell's PageHeader with the page's
 * name. The rail next to it is the settings navigation, so there is no logo,
 * breadcrumb or close button here; Back to chat lives at the top of the rail.
 * The name starts where every other page's does, not over the settings'
 * centred column: with the window controls at the row's end that column was
 * never where the form's is. While the rail is away the other settings pages are
 * too, so the way to them is a button with words, not the rail's icon alone.
 */
export function SettingsHeader({ category, query, onClear }: { category: SettingsCategory; query?: string; onClear?: () => void }) {
  const { t } = useTranslation('settings');
  if (query) return (
    <PageHeader railLabel={t('navigation.all')} title={`${t('search.results')} · ${query}`}>
      {/* It goes with the search, so the keyboard goes on to the page. */}
      <button type="button" onClick={() => { onClear?.(); focusSettingsContent(); }} className="ms-auto shrink-0 rounded px-2 py-1 text-xs text-text-link hover:bg-surface-hover">
        {t('navigation.clear')}
      </button>
    </PageHeader>
  );
  return <PageHeader railLabel={t('navigation.all')} title={t(category.label)} />;
}
