import { createContext, useContext, useState, type ReactNode } from 'react';
import { MagnifyingGlassIcon } from '@heroicons/react/20/solid';
import { useRouter } from '@/router';
import { useTranslation } from '@/i18n';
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

export function SettingsSearchInput() {
  const { t } = useTranslation('settings');
  const { query, setQuery } = useSettingsSearch();

  return (
    <div className="workbench-settings-search border-b border-border-default px-4 py-2.5">
      <div className="relative">
        <MagnifyingGlassIcon
          className="pointer-events-none absolute start-3 top-1/2 h-4 w-4 -translate-y-1/2 text-text-secondary"
          aria-hidden
        />
        <input
          type="search"
          value={query}
          aria-label={t('search.label')}
          placeholder={t('search.placeholder')}
          className="h-9 w-full rounded-lg border border-border-default bg-surface-raised ps-9 pe-3 text-sm text-text-primary placeholder:text-text-tertiary"
          onChange={(event) => setQuery(event.target.value)}
          onKeyDown={(event) => {
            // The first Escape clears the search; only the next one closes settings.
            if (event.key === 'Escape' && query) {
              event.stopPropagation();
              setQuery('');
            }
          }}
        />
      </div>
    </div>
  );
}
