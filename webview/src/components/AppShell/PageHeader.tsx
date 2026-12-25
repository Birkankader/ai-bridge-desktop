import { ArrowLeftIcon, ChevronRightIcon } from '@heroicons/react/24/outline';
import { useLocation, useNavigate } from 'react-router-dom';
import { useTranslation } from '@/i18n';
import { Route, routeToPath, withWorkingDir } from '@/router/routes';
import { historyIndex } from '@/router/historyIndex';
import type { ReactNode } from 'react';
import { useAppShellOrNull } from './AppShellContext';
import { RailToggleButton } from './RailToggleButton';
import { WindowControls } from './WindowControls';
import { useLedgerView } from '@/hooks/useLedgerView';

function BackButton() {
  const { t } = useTranslation('settings');
  const navigate = useNavigate();
  const location = useLocation();
  // A page that took the place of the window's first one has another key, but still nothing behind it.
  const nothingBehind = () => {
    const index = historyIndex();
    return index === null ? location.key === 'default' : index === 0;
  };
  return (
    <button type="button" title={t('navigation.back')} aria-label={t('navigation.back')}
      className="grid h-8 w-8 shrink-0 place-items-center rounded-lg text-text-secondary hover:bg-surface-hover"
      onClick={() => nothingBehind()
        ? navigate(withWorkingDir(routeToPath(Route.NEW_SESSION)), { replace: true })
        : navigate(-1)}>
      <ArrowLeftIcon className="h-4 w-4 rtl:-scale-x-100" />
    </button>
  );
}

interface Props {
  back?: boolean;
  /**
   * The page's name, its one `h1`. Absent when the page's body has the `h1` itself (the Teams
   * area names the open tab in large type under the row).
   */
  title?: string;
  /** Read the title out without drawing it, because the tabs in the row already say where you are. */
  titleHidden?: boolean;
  /** Words for the toggle that brings the rail back, where the rail holds more than the chats. */
  railLabel?: string;
  /** The rest of the row after the title, such as the page's tabs; it scrolls sideways when narrow. */
  children?: ReactNode;
}

/**
 * The header row of every page of the app shell that is not a conversation: Settings, the Teams
 * area, the Board, the scheduled tasks and the Guide. One row, as tall as the chat's top bar and
 * with its title type, that sits outside the page's scroller so no scrollbar runs through it,
 * drags the window (the title bar on Windows) and ends in the window controls. Its content starts
 * where the chat's title does, whatever column the page's body is drawn in. While the rail is
 * away, or is a drawer, the toggle that brings it back is at the inline start, where it is on
 * every screen.
 */
export function PageHeader({ title, titleHidden = false, railLabel, children, back }: Props) {
  const shell = useAppShellOrNull();
  // The Ledger view draws the page's name beside its tabs too, as the mockup does.
  const ledger = useLedgerView();
  const hidden = titleHidden && !ledger;
  const showToggle = shell !== null && (!shell.railVisible || shell.narrow);

  return (
    <header data-window-drag data-page-header className="flex h-[44px] shrink-0 items-center border-b border-border-default bg-surface-sunken">
      <div className="flex min-w-0 flex-1 items-center gap-2 ps-2">
        {showToggle && <RailToggleButton text={railLabel} />}
        {showToggle && railLabel && <ChevronRightIcon aria-hidden className="-mx-1 h-3 w-3 shrink-0 text-text-tertiary rtl:rotate-180" />}
        {back && shell && <BackButton />}
        {title !== undefined && (
          <h1 className={hidden ? 'sr-only' : 'm-0 min-w-0 flex-1 truncate ps-1 text-title font-medium leading-tight text-text-primary'}>
            {title}
          </h1>
        )}
        {children !== undefined && (
          <div className="flex min-w-0 flex-1 items-center overflow-x-auto ps-1">{children}</div>
        )}
      </div>
      <WindowControls />
    </header>
  );
}
