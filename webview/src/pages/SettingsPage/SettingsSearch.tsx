import { useLocation } from 'react-router-dom';
import { useAppShellOrNull } from '@/components/AppShell/AppShellContext';
import { createContext, useEffect, useContext, useState, type ReactNode } from 'react';
import { MagnifyingGlassIcon } from '@heroicons/react/20/solid';
import { useRouter } from '@/router';
import { useTranslation } from '@/i18n';
import { SETTINGS_SEARCH_INPUT_ID } from '@/components/AppShell/railState';
import { categoryById, categoryForRoute, type SettingEntry } from './catalog';

interface SettingsSearchValue {
  query: string;
  setQuery: (query: string) => void;
  /**
   * The setting the user went to from a result. Its page scrolls to it, marks
   * it and focuses its control. A new object per visit, so going to the same
   * setting twice still scrolls the second time.
   */
  target: { id: string } | null;
  openEntry: (entry: SettingEntry) => void;
  /** Leaves search: clears the query and the marked setting. */
  clear: () => void;
}

const SettingsSearchContext = createContext<SettingsSearchValue | null>(null);

export function SettingsSearchProvider({ children }: { children: ReactNode }) {
  const { route, navigate } = useRouter();
  const [query, setQuery] = useState('');
  const [target, setTarget] = useState<{ id: string } | null>(null);

  const location = useLocation();
  useEffect(() => {
    const id = location.state?.settingId;
    if (typeof id === 'string' && /^[a-z0-9-]+$/.test(id)) {
      setQuery('');
      setTarget({ id });
    }
  }, [location.key, location.state]);

  const value: SettingsSearchValue = {
    query,
    setQuery,
    target,
    openEntry: (entry) => {
      setTarget({ id: entry.id });
      setQuery('');
      // Already on that page: a second history entry for it would make Back a no-op.
      if (categoryForRoute(route).id !== entry.category) navigate(categoryById(entry.category).route);
    },
    clear: () => {
      setQuery('');
      setTarget(null);
    },
  };

  return <SettingsSearchContext.Provider value={value}>{children}</SettingsSearchContext.Provider>;
}

export function useSettingsSearch(): SettingsSearchValue {
  const value = useContext(SettingsSearchContext);
  if (!value) throw new Error('useSettingsSearch needs a SettingsSearchProvider');
  return value;
}

export function useShowSettingsPage() {
  const shell = useAppShellOrNull();
  return () => {
    if (!shell?.narrow) return;
    shell.hideRail();
    requestAnimationFrame(() => document.getElementById('settings-page')?.focus({ preventScroll: true }));
  };
}

export function SettingsSearchInput() {
  const shell = useAppShellOrNull();
  const showPage = useShowSettingsPage();
  const { t } = useTranslation('settings');
  const { query, setQuery } = useSettingsSearch();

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
