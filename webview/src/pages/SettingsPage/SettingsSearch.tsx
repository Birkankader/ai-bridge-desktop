import { useLocation } from 'react-router-dom';
import { useAppShellOrNull } from '@/components/AppShell/AppShellContext';
import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { MagnifyingGlassIcon } from '@heroicons/react/20/solid';
import { useRouter } from '@/router';
import { useTranslation } from '@/i18n';
import { SETTINGS_SEARCH_INPUT_ID } from '@/components/AppShell/railState';
import { useSettingsOrNull } from '@/contexts/SettingsContext';
import { useShowGlobalScope } from './common/useShowGlobalScope';
import { SETTINGS_ENTRIES, categoryById, categoryForRoute, type SettingEntry } from './catalog';
import { useIsPerProject } from './perProject';

/** What is typed in the search field. */
interface SettingsQueryValue {
  query: string;
  /** Typing leaves the setting an earlier search led to. */
  setQuery: (query: string) => void;
  /** Leaves search: clears the query and the marked setting. */
  clear: () => void;
}

/** Where a result or a link leads. Apart from the query, so the page behind the results is not drawn again at every letter. */
interface SettingsSearchValue {
  /**
   * The setting the user went to from a result. Its page scrolls to it, marks
   * it and focuses its control. A new object per visit, so going to the same
   * setting twice still scrolls the second time.
   */
  target: { id: string } | null;
  openEntry: (entry: SettingEntry) => void;
}

/** The content column's two scrollers: the page, and the results that cover it while a search is typed. */
export const SETTINGS_PAGE_ID = 'settings-page';
export const SETTINGS_RESULTS_ID = 'settings-results';

const SettingsQueryContext = createContext<SettingsQueryValue | null>(null);
const SettingsSearchContext = createContext<SettingsSearchValue | null>(null);

export function SettingsSearchProvider({ children }: { children: ReactNode }) {
  const { route, navigate } = useRouter();
  const [query, setTyped] = useState('');
  const [target, setTarget] = useState<{ id: string } | null>(null);
  const scope = useSettingsOrNull()?.scope;
  const isPerProject = useIsPerProject();
  const showGlobalScope = useShowGlobalScope();

  /** Goes to a setting and its page, on "All projects" when "This project" does not show it. */
  const aimAt = useRef<(entry: SettingEntry, replace: boolean) => void>(() => {});
  aimAt.current = (entry, replace) => {
    setTyped('');
    if (scope === 'project' && !isPerProject(entry)) showGlobalScope?.();
    // Already on that page: a second history entry for it would make Back a no-op.
    if (categoryForRoute(route).id === entry.category) setTarget({ id: entry.id });
    // The page takes the setting from its place in the history, so Back and forward know it too.
    else navigate(categoryById(entry.category).route, { replace, settingId: entry.id });
  };

  const location = useLocation();
  useEffect(() => {
    const id: unknown = location.state?.settingId;
    const entry = SETTINGS_ENTRIES.find((candidate) => candidate.id === id);
    // The link may be older than the setting's page (a restored window, a retired route) and goes on to it.
    if (entry) { aimAt.current(entry, true); return; }
    // A page asked for by its own name is shown as it is, from its top.
    setTyped('');
    setTarget(null);
  }, [location.key, location.state]);

  const setQuery = useCallback((next: string) => { setTyped(next); setTarget(null); }, []);
  const queryValue = useMemo<SettingsQueryValue>(() => ({ query, setQuery, clear: () => setQuery('') }), [query, setQuery]);
  const openEntry = useCallback((entry: SettingEntry) => aimAt.current(entry, false), []);
  const value = useMemo<SettingsSearchValue>(() => ({ target, openEntry }), [target, openEntry]);

  return (
    <SettingsQueryContext.Provider value={queryValue}>
      <SettingsSearchContext.Provider value={value}>{children}</SettingsSearchContext.Provider>
    </SettingsQueryContext.Provider>
  );
}

export function useSettingsQuery(): SettingsQueryValue {
  const value = useContext(SettingsQueryContext);
  if (!value) throw new Error('useSettingsQuery needs a SettingsSearchProvider');
  return value;
}

export function useSettingsSearch(): SettingsSearchValue {
  const value = useContext(SettingsSearchContext);
  if (!value) throw new Error('useSettingsSearch needs a SettingsSearchProvider');
  return value;
}

/** Puts the keyboard on what the content column shows: the results of a search, else the page. */
export function focusSettingsContent() {
  requestAnimationFrame(() => {
    const shown = document.getElementById(SETTINGS_RESULTS_ID) ?? document.getElementById(SETTINGS_PAGE_ID);
    shown?.focus({ preventScroll: true });
  });
}

export function useShowSettingsPage() {
  const shell = useAppShellOrNull();
  return () => {
    if (!shell?.narrow) return;
    shell.hideRail();
    focusSettingsContent();
  };
}

export function SettingsSearchInput() {
  const shell = useAppShellOrNull();
  const showPage = useShowSettingsPage();
  const { t } = useTranslation('settings');
  const { query, setQuery } = useSettingsQuery();

  // The same field as the chat rail's search, one row above the page list: a
  // magnifier, the query, and Escape emptying it. Escape never leaves Settings.
  return (
    <div className="flex h-[32px] shrink-0 items-center gap-2.5 rounded-[8px] border border-border-default bg-surface-raised px-2.5 text-text-secondary focus-within:border-border-focus">
      <MagnifyingGlassIcon className="h-4 w-4 shrink-0" aria-hidden />
      <input
        id={SETTINGS_SEARCH_INPUT_ID}
        type="search"
        value={query}
        aria-label={t('search.label')}
        placeholder={t('search.placeholder')}
        className="min-w-0 flex-1 bg-transparent text-title text-text-primary outline-none placeholder:text-text-secondary"
        onChange={(event) => setQuery(event.target.value)}
        onKeyDown={(event) => {
          if (event.key === 'Enter' && !event.nativeEvent.isComposing && query.trim()) {
            event.preventDefault();
            showPage();
            // Past the page list, straight to the results.
            if (!shell?.narrow) focusSettingsContent();
          }
          if (event.key === 'Escape' && query) {
            event.stopPropagation();
            setQuery('');
          }
        }}
      />
      {shell?.narrow && query.trim() && (
        <button type="button" className="shrink-0 text-xs font-medium text-text-link" onClick={showPage}>
          {t('navigation.show')}
        </button>
      )}
    </div>
  );
}
