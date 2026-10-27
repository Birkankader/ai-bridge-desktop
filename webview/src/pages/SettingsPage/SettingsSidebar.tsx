import { ROUTE_META, ICON_COMPONENTS } from '@/router/routes';
import { useRouter } from '@/router';
import { useTranslation } from '@/i18n';
import { availableCategories, type SettingsCategory } from './catalog';
import { useSettingsSearch } from './SettingsSearch';

/** The categories, named as on their pages. None is marked while search results are shown. */
export function SettingsSidebar({ current }: { current: SettingsCategory | null }) {
  const { navigate } = useRouter();
  const { clear } = useSettingsSearch();
  const { t } = useTranslation('settings');

  return (
    <nav aria-label={t('layout.title')} className="workbench-settings-nav w-48 flex-shrink-0 border-e border-border-default py-4 bg-surface-base">
      <ul className="space-y-1 px-2">
        {availableCategories().map((category) => {
          const icon = ROUTE_META[category.route].icon;
          const Icon = icon ? ICON_COMPONENTS[icon] : null;
          const isActive = current?.id === category.id;
          return (
            <li key={category.id}>
              <button
                type="button"
                aria-current={isActive ? 'page' : undefined}
                onClick={() => {
                  clear();
                  if (!isActive) navigate(category.route);
                }}
                className={`w-full flex items-center gap-2 px-3 py-2 rounded-lg text-sm transition-colors ${
                  isActive ? 'bg-surface-overlay text-text-primary' : 'text-text-secondary hover:text-text-primary hover:bg-surface-hover'
                }`}
              >
                {Icon && <Icon className="w-4 h-4" />}
                <span>{t(category.label)}</span>
              </button>
            </li>
          );
        })}
      </ul>
    </nav>
  );
}
