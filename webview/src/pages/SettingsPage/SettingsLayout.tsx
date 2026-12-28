import { useEffect, useMemo } from 'react';
import { useSettingsOrNull } from '@/contexts/SettingsContext';
import { useShowGlobalScope } from './common/useShowGlobalScope';
import { SettingsHeader } from './SettingsHeader';
import { ScopeTabs } from './ScopeTabs';
import { CategoryPage } from './CategoryPage';
import { SearchResults } from './SearchResults';
import { SETTINGS_PAGE_ID, SETTINGS_RESULTS_ID, useSettingsQuery } from './SettingsSearch';
import { searchSettings, type SettingsCategory } from './catalog';
import { UpdateBanner } from '@/components/AppUpdate/UpdateBanner';
import { useTranslation } from '@/i18n';
import { useEveryLanguage } from '@/i18n/useEveryLanguage';

/**
 * The content column: its own header row, the update banner, the scope tabs and
 * the page. While a search is typed, its results cover the page, which waits
 * behind them as it was left: a form half filled in is still there afterwards.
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
  const { query, clear } = useSettingsQuery();
  const searching = query.trim() !== '';
  const everyLanguage = useEveryLanguage();
  // eslint-disable-next-line react-hooks/exhaustive-deps -- `t` reads the texts of the languages that have just loaded
  const { items: results, close } = useMemo(() => searchSettings(query, t), [query, t, everyLanguage]);
  const scope = useSettingsOrNull()?.scope;
  // The scope tabs only where a value on screen has a scope to switch, and among results as long as
  // "This project" is chosen: what is greyed for it there can be changed only by leaving it.
  const showScopeTabs = searching
    ? scope === 'project' || results.some((entry) => entry.scoped)
    : category.scoped;
  // A choice nobody can see must not hold: a page without the tabs, and everything outside Settings
  // (the theme button, the zoom keys), is about all projects.
  const showGlobalScope = useShowGlobalScope();
  useEffect(() => { if (!showScopeTabs) showGlobalScope?.(); }, [showScopeTabs, showGlobalScope]);
  useEffect(() => () => showGlobalScope?.(), [showGlobalScope]);

  // One element for as long as the page is the same, so typing a search does not draw it again behind the results.
  const page = useMemo(() => <CategoryPage category={category} />, [category]);
  const top = <><UpdateBanner />{showScopeTabs && <ScopeTabs />}</>;
  const scroller = 'min-h-0 flex-1 overflow-y-auto outline-none';
  const content = 'workbench-settings-content workbench-settings-column';

  return (
    <div className="scene-through workbench-settings flex h-full flex-col bg-surface-base">
      <SettingsHeader category={category} query={query.trim()} onClear={clear} />
      {/* Always there, so a screen reader hears what a search found as it changes. */}
      <p role="status" className="sr-only">
        {searching && (results.length === 0 ? t('search.empty') : close ? t('search.close') : t('search.found', { count: results.length }))}
      </p>
      {searching && (
        <div id={SETTINGS_RESULTS_ID} tabIndex={-1} className={scroller}>
          {top}
          <div className={content}><SearchResults results={results} close={close} /></div>
        </div>
      )}
      <div key={category.id} id={SETTINGS_PAGE_ID} hidden={searching} tabIndex={-1} className={scroller}>
        {!searching && top}
        <div className={content}>{page}</div>
      </div>
    </div>
  );
}
