import { SettingRow } from './common';
import { useScopeKey } from './common/useScopeKey';
import { useTranslation } from '@/i18n';
import { HARNESS_LABELS } from '@/shared';
import { categoryById, labelOf, type SettingEntry } from './catalog';
import { useSettingsSearch } from './SettingsSearch';

/**
 * Search results in place of the page. A row shows up as itself, so it can be
 * changed right here; its breadcrumb says where it lives and goes there. A
 * panel (a box of its own, such as the MCP servers) is opened on its page.
 */
export function SearchResults({ results }: { results: SettingEntry[] }) {
  const { t } = useTranslation('settings');
  const { openEntry } = useSettingsSearch();
  const scopeKey = useScopeKey();

  if (results.length === 0) {
    return <p role="status" className="py-2 text-sm text-text-secondary">{t('search.empty')}</p>;
  }

  return (
    // Keyed by scope like a page, so a draft being saved stays with its scope.
    <section key={scopeKey} aria-label={t('search.results')} className="workbench-setting-section">
      <div className="workbench-setting-section-body">
        {results.map((entry) => {
          const category = categoryById(entry.category);
          const crumb = [t(category.label), entry.agent && HARNESS_LABELS[entry.agent], entry.group && t(entry.group)].filter(Boolean).join(' › ');
          const Row = entry.component;
          return (
            <div key={entry.id} data-setting-id={entry.id} className="workbench-setting-entry">
              <button type="button" className="workbench-setting-crumb" onClick={() => openEntry(entry)}>
                {crumb}
              </button>
              {entry.kind === 'row' ? <Row /> : (
                <SettingRow label={labelOf(entry, t)} description={entry.description && t(entry.description)}>
                  <button
                    type="button"
                    onClick={() => openEntry(entry)}
                    className="rounded-lg border border-border-default bg-surface-overlay px-3 py-1.5 text-sm text-text-primary transition-colors hover:bg-surface-hover"
                  >
                    {t('search.open')}
                  </button>
                </SettingRow>
              )}
            </div>
          );
        })}
      </div>
    </section>
  );
}
