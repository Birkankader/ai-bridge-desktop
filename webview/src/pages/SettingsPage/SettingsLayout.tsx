import { SettingsHeader } from './SettingsHeader';
import { SettingsSidebar } from './SettingsSidebar';
import { ScopeTabs } from './ScopeTabs';
import { CategoryPage } from './CategoryPage';
import { SearchResults } from './SearchResults';
import { SettingsSearchInput, useSettingsSearch } from './SettingsSearch';
import { categoryById, findSettings, type SettingsCategory } from './catalog';
import { useTranslation } from '@/i18n';

/**
 * Header, search, the category list and the page. While a search is typed, its
 * results take the page's place. In a narrow panel the category list turns into
 * a scrollable strip above the page (workbench.css).
 */
export function SettingsLayout({ category }: { category: SettingsCategory }) {
  const { t } = useTranslation('settings');
  const { query } = useSettingsSearch();
  const searching = query.trim() !== '';
  const results = searching ? findSettings(query, t) : [];
  // The scope tabs only where a value on screen has a scope to switch.
  const showScopeTabs = searching
    ? results.some((entry) => categoryById(entry.category).scoped)
    : category.scoped;

  return (
    <div className="workbench-settings flex flex-col h-full bg-surface-base">
      <SettingsHeader category={category} />
      <SettingsSearchInput />
      <div className="workbench-settings-body flex flex-1 overflow-hidden relative">
        <SettingsSidebar current={searching ? null : category} />
        <main className="workbench-settings-main flex-1 min-w-0 overflow-y-auto">
          {showScopeTabs && <ScopeTabs />}
          <div className="workbench-settings-content p-3 xs:p-6">
            {searching ? <SearchResults results={results} /> : <CategoryPage category={category} />}
          </div>
        </main>
      </div>
    </div>
  );
}
