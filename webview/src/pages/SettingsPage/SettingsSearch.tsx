import { createContext, useContext, useEffect, useRef, useState, type ReactNode } from 'react';
import { Route, useRouter } from '@/router';
import { useTranslation } from '@/i18n';
import { useSettings } from '@/contexts/SettingsContext';

type SearchTarget = { id: string; label: string; route: Route; details?: string; keywords: string };
export const SETTINGS_SEARCH_TARGETS: SearchTarget[] = [
  { id: 'low-resource', label: 'aibridge:performance.title', route: Route.SETTINGS_GENERAL, details: 'chat', keywords: 'ram cpu memory performance kaynak bellek düşük low resource' },
  { id: 'auto-resume', label: 'general.autoResumeOnLimit.label', route: Route.SETTINGS_GENERAL, details: 'chat', keywords: 'otomatik devam auto resume limit retry' },
  { id: 'send-key', label: 'general.useCtrlEnterToSend.label', route: Route.SETTINGS_GENERAL, keywords: 'enter gönder send ctrl cmd keyboard klavye' },
  { id: 'response-language', label: 'general.language.label', route: Route.SETTINGS_GENERAL, keywords: 'language yanıt dil cevap response' },
  { id: 'permissions', label: 'nav.permissions', route: Route.SETTINGS_GENERAL, keywords: 'izin onay güvenlik permission approval mode mod' },
  { id: 'diff-view', label: 'diffView.sectionTitle', route: Route.SETTINGS_APPEARANCE, details: 'appearance', keywords: 'diff incele değişiklik review edit compare' },
  { id: 'density', label: 'density.label', route: Route.SETTINGS_APPEARANCE, keywords: 'rahat kompakt yoğunluk comfortable compact density hedef' },
  { id: 'appearance', label: 'appearance.title', route: Route.SETTINGS_APPEARANCE, keywords: 'theme font size tema yazı boyut renk görünüm dil language' },
  { id: 'connection', label: 'office.connectionAction', route: Route.SETTINGS_CLI, keywords: 'mcp cli node bağlantı connection hesap account provider model' },
];

const SearchContext = createContext<SearchTarget | null>(null);
const normalized = (value: string) => value.toLocaleLowerCase('tr').normalize('NFD').replace(/[\u0300-\u036f]/g, '').replace(/ı/g, 'i');
export function findSettings(query: string, label: (key: string) => string) {
  const words = normalized(query).trim().split(/\s+/).filter(Boolean);
  return words.length ? SETTINGS_SEARCH_TARGETS.filter(item => {
    const text = normalized(`${label(item.label)} ${item.keywords}`);
    return words.every(word => text.includes(word));
  }) : [];
}

export function SettingsSearchProvider({ children }: { children: ReactNode }) {
  const { t } = useTranslation('settings');
  const { navigate } = useRouter();
  const { scope } = useSettings();
  const [query, setQuery] = useState('');
  const [target, setTarget] = useState<SearchTarget | null>(null);
  const results = findSettings(query, key => t(key, { modifier: 'Ctrl/Cmd' }));
  return <SearchContext.Provider value={target}>
    <div className="workbench-settings-search border-b border-border-default px-4 py-2">
      <input type="search" value={query} aria-label={t('search.label')} placeholder={t('search.placeholder')}
        className="w-full rounded border border-border-default bg-surface-base px-3 py-2 text-sm text-text-primary"
        onChange={event => { setQuery(event.target.value); setTarget(null); }} />
      {query.trim() && <div className="max-h-48 overflow-y-auto" aria-label={t('search.results')}>
        {!results.length && <p role="status" className="py-2 text-sm text-text-secondary">{t('search.empty')}</p>}
        {results.map(item => <button key={item.id} type="button" className="flex w-full flex-wrap justify-between gap-2 rounded px-2 py-2 text-left text-sm hover:bg-surface-hover"
          onClick={() => { setTarget({ ...item }); setQuery(''); navigate(item.route); }}>
          <span>{t(item.label, { modifier: 'Ctrl/Cmd' })}</span>
          <span className="text-text-tertiary">{item.id === 'connection' ? t('search.connectionScope') : t(`scope.${scope}`)}</span>
        </button>)}
      </div>}
    </div>
    {children}
  </SearchContext.Provider>;
}

export function useSearchDetails(id?: string): boolean {
  return useContext(SearchContext)?.details === id && id !== undefined;
}

/** Render only the selected section, then focus its real control after it mounts. */
export function SettingsTarget({ id, children }: { id: string; children: ReactNode }) {
  const target = useContext(SearchContext);
  const ref = useRef<HTMLDivElement>(null);
  const selected = target?.id === id;
  useEffect(() => {
    if (!selected) return;
    ref.current?.scrollIntoView?.({ block: 'center' });
    const control = ref.current?.querySelector<HTMLElement>('input:not([disabled]),button:not([disabled]),select:not([disabled])');
    (control ?? ref.current)?.focus({ preventScroll: true });
  }, [selected, target]);
  return <div ref={ref} tabIndex={-1} className={selected ? 'workbench-setting-match' : undefined}>{children}</div>;
}
