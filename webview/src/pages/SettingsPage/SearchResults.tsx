import { SettingRow } from './common';
import { useSettings } from '@/contexts/SettingsContext';
import { SharedProfile } from './Model/SharedProfile';
import { useScopeKey } from './common/useScopeKey';
import { useTranslation } from '@/i18n';
import { HARNESS_LABELS } from '@/shared';
import { categoryById, labelOf, type SettingEntry } from './catalog';
import { useSettingsSearch } from './SettingsSearch';
import { Button } from '@/components/Button';

/**
 * Search results in place of the page. A row shows up as itself, so it can be
 * changed right here; its breadcrumb says where it lives and goes there. A
 * panel (a box of its own, such as the MCP servers) is opened on its page.
 */
export function SearchResults({ results }: { results: SettingEntry[] }) {
  const { t } = useTranslation('settings');
  const { openEntry } = useSettingsSearch();
  const scopeKey = useScopeKey();
  const { scope } = useSettings();

  const shared = scope === 'project' && results.some(entry => entry.agent === 'native');
  if (results.length === 0) {
    return <p role="status" className="py-2 text-sm text-text-secondary">{t('search.empty')}</p>;
  }

  return (
    // Keyed by scope like a page, so a draft being saved stays with its scope.
    <section key={scopeKey} aria-label={t('search.results')} className="workbench-setting-section">
      <div className="workbench-setting-section-body">
        {shared && <SharedProfile />}
        {results.filter(entry => !shared || entry.agent !== 'native').map((entry) => {
          const category = categoryById(entry.category);
          const crumb = [t(category.label), entry.agent && HARNESS_LABELS[entry.agent], entry.group && t(entry.group)].filter(Boolean).join(' › ');
          const Row = entry.component;
          return (
            <div key={entry.id} data-setting-id={entry.id} data-setting-key={entry.kind === 'row' ? entry.settingKey : undefined} className="workbench-setting-entry">
              <button type="button" className="workbench-setting-crumb" onClick={() => openEntry(entry)}>
                {crumb}
              </button>
              {entry.kind === 'row' ? <Row /> : (
                <SettingRow label={labelOf(entry, t)} description={entry.description && t(entry.description)}>
                  <Button variant="line"
                    onClick={() => openEntry(entry)}
                  >
                    {t('search.open')}
                  </Button>
                </SettingRow>
              )}
            </div>
          );
        })}
      </div>
    </section>
  );
}
