import { SettingRow } from './common';
import { SettingEntryView } from './common/SettingEntryView';
import { useSettings } from '@/contexts/SettingsContext';
import { useScopeKey } from './common/useScopeKey';
import { useTranslation } from '@/i18n';
import { HARNESS_LABELS } from '@/shared';
import { DEFAULT_SETTINGS } from '@/types/settings';
import { categoryById, labelOf, type SettingEntry } from './catalog';
import { useSettingsSearch } from './SettingsSearch';
import { useIsPerProject } from './perProject';
import { Button } from '@/components/Button';

/** What a description means by its `{{value}}`: the default of the setting, as its own row says it. */
function defaultOf(entry: SettingEntry): string {
  return String((DEFAULT_SETTINGS as unknown as Record<string, unknown>)[entry.settingKey ?? ''] ?? '');
}

/**
 * Search results in place of the page. A row shows up as itself, so it can be
 * changed right here; its breadcrumb says where it lives and goes there. A
 * panel (a box of its own, such as the MCP servers) is opened on its page, and
 * so is a setting for all projects found from "This project".
 * When no setting has every word, the nearest are shown and said to be that (`close`). SettingsLayout
 * reads the outcome out.
 */
export function SearchResults({ results, close = false }: { results: SettingEntry[]; close?: boolean }) {
  const { t } = useTranslation('settings');
  const { openEntry } = useSettingsSearch();
  const scopeKey = useScopeKey();
  const { scope } = useSettings();
  const isPerProject = useIsPerProject();

  if (results.length === 0) {
    return <p className="py-2 text-sm text-text-secondary">{t('search.empty')}</p>;
  }

  return (
    <>
      {close && <p className="m-0 pb-3 text-sm text-text-secondary">{t('search.close')}</p>}
      {/* Keyed by scope like a page, so a draft being saved stays with its scope. */}
      <section key={scopeKey} aria-label={t('search.results')} className="workbench-setting-section">
        <div className="workbench-setting-section-body">
          {results.map((entry) => {
            // The page, the agent and the box, without a name said twice in a row ("Chat › Chat").
            const crumb = [t(categoryById(entry.category).label), entry.agent && HARNESS_LABELS[entry.agent], entry.group && t(entry.group)]
              .filter(Boolean)
              .filter((part, at, parts) => part !== parts[at - 1])
              .join(' › ');
            const here = entry.kind === 'row' && (scope !== 'project' || isPerProject(entry));
            return (
              <div key={entry.id} data-setting-id={entry.id} data-setting-key={here ? entry.settingKey : undefined} className="workbench-setting-entry">
                <button type="button" className="workbench-setting-crumb" onClick={() => openEntry(entry)}>
                  {crumb}
                </button>
                {here ? <SettingEntryView entry={entry} /> : (
                  <SettingRow label={labelOf(entry, t)} description={entry.description && t(entry.description, { value: defaultOf(entry) })}>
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
    </>
  );
}
