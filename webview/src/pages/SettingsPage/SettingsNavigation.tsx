import { useEffect, useRef } from 'react';
import { ArrowLeftIcon } from '@heroicons/react/24/outline';
import { ROUTE_META, ICON_COMPONENTS } from '@/router/routes';
import { useRouter } from '@/router';
import { useTranslation } from '@/i18n';
import { availableCategories, type SettingsCategory } from './catalog';
import { SettingsSearchInput, useSettingsSearch } from './SettingsSearch';
import { useCloseSettings } from './useCloseSettings';

/**
 * The settings navigation, drawn in the app shell's own rail while a settings
 * page is open: back to chat, the settings search and the page list, with the
 * user menu at the foot (SessionRail renders it). Same width, same drawer, same
 * Ctrl+B as the chat rail; there is no second column beside it.
 */
export function SettingsNavigation({ current }: { current: SettingsCategory }) {
  const { navigate } = useRouter();
  const { clear, query } = useSettingsSearch();
  const close = useCloseSettings();
  const { t } = useTranslation('settings');
  const currentRef = useRef<HTMLButtonElement>(null);
  // A search replaces the page, so no page is marked while results are shown.
  const searching = query.trim() !== '';

  // In a narrow window the rail is a drawer whose list scrolls: keep the page
  // on screen in view, e.g. after a search result opened it.
  useEffect(() => {
    currentRef.current?.scrollIntoView?.({ block: 'nearest', inline: 'nearest' });
  }, [current.id]);

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-2">
      <button
        type="button"
        onClick={close}
        className="flex h-[36px] shrink-0 items-center gap-2.5 rounded-[8px] px-2.5 text-start text-[1.0769rem] font-semibold text-text-primary hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
      >
        <ArrowLeftIcon className="h-4 w-4 shrink-0 rtl:-scale-x-100" aria-hidden />
        {t('layout.backToChat')}
      </button>

      <SettingsSearchInput />

      <div className="shell-rail-list -mx-1 min-h-0 flex-1 overflow-y-auto px-1">
        <ul className="flex flex-col gap-0.5">
          {availableCategories().map((category) => {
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
                    if (!isActive) navigate(category.route);
                  }}
                  className={[
                    'flex h-[32px] w-full items-center gap-2.5 rounded-[8px] px-2.5 text-start text-[1.0769rem] transition-colors',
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
    </div>
  );
}
