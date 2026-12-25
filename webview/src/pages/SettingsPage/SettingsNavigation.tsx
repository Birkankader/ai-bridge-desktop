import { useLocation } from 'react-router-dom';
import { useEffect, useRef } from 'react';
import { ArrowLeftIcon } from '@heroicons/react/24/outline';
import { Route, pathToRoute, ROUTE_META, ICON_COMPONENTS } from '@/router/routes';
import { useRouter } from '@/router';
import { useTranslation } from '@/i18n';
import { availableCategories, type CategorySection, type SettingsCategory } from './catalog';
import { SettingsSearchInput, useSettingsQuery, useShowSettingsPage } from './SettingsSearch';
import { useCloseSettings } from './useCloseSettings';

/**
 * The settings navigation, drawn in the app shell's own rail while a settings
 * page is open: back to chat, the settings search and the page list, with the
 * user menu at the foot (SessionRail renders it). Same width, same drawer, same
 * Ctrl+B as the chat rail; there is no second column beside it.
 */
export function SettingsNavigation({ current }: { current: SettingsCategory }) {
  const { navigate } = useRouter();
  const { clear, query } = useSettingsQuery();
  const close = useCloseSettings();
  const showPage = useShowSettingsPage();
  const background = useLocation().state?.backgroundLocation;
  const returnsToChat = !background || [Route.NEW_SESSION, Route.SESSION].includes(pathToRoute(background.pathname));
  const { t } = useTranslation('settings');
  const currentRef = useRef<HTMLButtonElement>(null);
  // A search covers the page, so no page is marked while results are shown.
  const searching = query.trim() !== '';
  const categories = availableCategories();
  // The pages under two headings, what the agent does and the app, in the catalog's order.
  const sections: CategorySection[] = [...new Set(categories.map((category) => category.section))];

  // In a narrow window the rail is a drawer whose list scrolls: keep the page
  // on screen in view, e.g. after a search result opened it.
  useEffect(() => {
    currentRef.current?.scrollIntoView?.({ block: 'nearest', inline: 'nearest' });
  }, [current.id]);

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-2">
      <button
        type="button"
        onClick={() => { showPage(); close(); }}
        className="flex h-[36px] shrink-0 items-center gap-2.5 rounded-[8px] px-2.5 text-start text-title font-semibold text-text-primary hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
      >
        <ArrowLeftIcon className="h-4 w-4 shrink-0 rtl:-scale-x-100" aria-hidden />
        {t(returnsToChat ? 'layout.backToChat' : 'navigation.back')}
      </button>

      <SettingsSearchInput />

      <div className="shell-rail-list -mx-1 min-h-0 flex-1 overflow-y-auto px-1">
        {sections.map((section, index) => (
          <div key={section} role="group" aria-labelledby={`settings-nav-${section}`}>
            <p
              id={`settings-nav-${section}`}
              className={`${index === 0 ? '' : 'mt-3 '}mb-1 px-2.5 text-caption font-semibold text-text-tertiary`}
            >
              {t(`navSection.${section}`)}
            </p>
            <ul className="flex flex-col gap-0.5">
              {categories.filter((category) => category.section === section).map((category) => {
                const icon = ROUTE_META[category.route].icon;
                const Icon = icon ? ICON_COMPONENTS[icon] : null;
                const isActive = !searching && current.id === category.id;
                return (
                  <li key={category.id}>
                    <button
                      ref={isActive ? currentRef : undefined}
                      type="button"
                      aria-current={isActive ? 'page' : undefined}
                      onClick={() => {
                        clear();
                        if (current.id !== category.id) navigate(category.route);
                        showPage();
                      }}
                      className={[
                        'flex h-[32px] w-full items-center gap-2.5 rounded-[8px] px-2.5 text-start text-title transition-colors',
                        'focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus',
                        isActive
                          ? 'bg-surface-pressed font-semibold text-text-primary'
                          : 'text-text-secondary hover:bg-surface-hover hover:text-text-primary',
                      ].join(' ')}
                    >
                      {Icon && <Icon className="h-4 w-4 shrink-0" aria-hidden />}
                      <span className="truncate">{t(category.label)}</span>
                    </button>
                  </li>
                );
              })}
            </ul>
          </div>
        ))}
      </div>
    </div>
  );
}
