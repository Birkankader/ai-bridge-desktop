import { SettingsHeader } from './SettingsHeader';
import { ScopeTabs } from './ScopeTabs';
import { CategoryPage } from './CategoryPage';
import { SearchResults } from './SearchResults';
import { useSettingsSearch } from './SettingsSearch';
import { categoryById, findSettings, type SettingsCategory } from './catalog';
import { UpdateBanner } from '@/components/AppUpdate/UpdateBanner';
import { useTranslation } from '@/i18n';

/**
 * The content column: its own header row, the update banner, the scope tabs and
 * the page. While a search is typed, its results take the page's place.
 *
 * The page list and the search field are not here: while a settings page is
 * open the app shell's rail is the settings navigation (see SettingsPage and
 * SessionRail), so there is one sidebar, not two.
 *
 * The header is a row of its own, OUTSIDE the scroller: the scrollbar must not
 * run through the title bar, shift the window buttons or add a horizontal bar,
 * and the bar has the same height and control position as every other window
 * route. The sheet below it scrolls; the title stays put.
 */
export function SettingsLayout({ category }: { category: SettingsCategory }) {
  const { t } = useTranslation('settings');
  const { query, clear } = useSettingsSearch();
  const searching = query.trim() !== '';
  const results = searching ? findSettings(query, t) : [];
  // The scope tabs only where a value on screen has a scope to switch.
  const showScopeTabs = searching
    ? results.some((entry) => categoryById(entry.category).scoped)
    : category.scoped;

  return (
    <div className="workbench-settings flex h-full flex-col bg-surface-base">
      <SettingsHeader category={category} query={query.trim()} onClear={clear} />
      <div key={searching ? 'results' : category.id} id="settings-page" tabIndex={-1} className="min-h-0 flex-1 overflow-y-auto outline-none">
        <UpdateBanner />
        {showScopeTabs && <ScopeTabs />}
        <div className="workbench-settings-content workbench-settings-column">
          {searching ? <SearchResults results={results} /> : <CategoryPage category={category} />}
        </div>
      </div>
    </div>
  );
}
