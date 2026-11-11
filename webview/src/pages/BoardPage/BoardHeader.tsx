import { RailToggleButton } from '@/components/AppShell/RailToggleButton';
import { WindowControls } from '@/components/AppShell/WindowControls';
import { useAppShellOrNull } from '@/components/AppShell/AppShellContext';
import { useTranslation } from '@/i18n';

export type BoardTab = 'issues' | 'pullRequests';
const TABS: BoardTab[] = ['issues', 'pullRequests'];

/**
 * The board's header row, as tall as the chat's shell header and the settings header, outside the
 * scroller. It holds the tab row (Issues, Pull requests). While the rail is away the toggle that
 * brings it back sits at the inline start, where it is on every other page.
 */
export function BoardHeader({ tab, onTab }: { tab: BoardTab; onTab: (tab: BoardTab) => void }) {
  const { t } = useTranslation('board');
  const shell = useAppShellOrNull();
  const showToggle = shell !== null && (!shell.railVisible || shell.narrow);

  return (
    <header data-window-drag className="flex h-[44px] shrink-0 items-center gap-2 border-b border-border-default bg-surface-sunken ps-2">
      {showToggle && <RailToggleButton />}
      <h1 className="sr-only">{t('title')}</h1>
      <div role="tablist" aria-label={t('title')} className="flex min-w-0 flex-1 items-center gap-1 overflow-x-auto ps-1">
        {TABS.map(each => (
          <button
            key={each}
            type="button"
            role="tab"
            aria-selected={tab === each}
            data-board-tab={each}
            onClick={() => onTab(each)}
            className={`shrink-0 rounded-md px-2.5 py-1 text-sm focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-border-focus ${tab === each ? 'bg-surface-pressed font-semibold text-text-primary' : 'text-text-secondary hover:bg-surface-hover hover:text-text-primary'}`}
          >
            {t(`tabs.${each}`)}
          </button>
        ))}
      </div>
      <WindowControls />
    </header>
  );
}
