import { useTranslation } from '@/i18n';
import { availableEntries, categoryById, labelOf, type SettingsCategory } from '../catalog';
import { useSettingsSearch } from '../SettingsSearch';

/**
 * At the foot of a page: the settings people open this page for although they live on another one
 * (`soughtOn` in the catalog), each a link that goes there and onto the setting itself.
 */
export function RelatedSettings({ category }: { category: SettingsCategory }) {
  const { t } = useTranslation('settings');
  const { openEntry } = useSettingsSearch();
  const related = availableEntries().filter((entry) => entry.soughtOn?.includes(category.id));
  if (related.length === 0) return null;
  return (
    <nav aria-label={t('related.title')} className="workbench-related-settings">
      <h2>{t('related.title')}</h2>
      <ul>
        {related.map((entry) => (
          <li key={entry.id}>
            <button type="button" onClick={() => openEntry(entry)}>{labelOf(entry, t)}</button>
            <span>{t(categoryById(entry.category).label)}</span>
          </li>
        ))}
      </ul>
    </nav>
  );
}
