import { RailToggleButton } from '@/components/AppShell/RailToggleButton';
import { WindowControls } from '@/components/AppShell/WindowControls';
import { useAppShellOrNull } from '@/components/AppShell/AppShellContext';
import { useTranslation } from '@/i18n';

/**
 * The page's own header row, as tall as the chat's shell header and the settings header, and
 * outside the scroller so the scrollbar never runs through the title bar. While the rail is away
 * the toggle that brings it back sits at the inline start, where it is on every other page.
 */
export function TeamsHeader() {
  const { t } = useTranslation('teams');
  const shell = useAppShellOrNull();
  const showToggle = shell !== null && (!shell.railVisible || shell.narrow);
  return (
    <header data-window-drag className="flex h-[44px] shrink-0 items-center gap-2 border-b border-border-default bg-surface-sunken ps-2">
      {showToggle && <RailToggleButton />}
      <h1 className="m-0 min-w-0 flex-1 truncate ps-2 text-[1rem] font-semibold leading-tight">{t('title')}</h1>
      <WindowControls />
    </header>
  );
}
