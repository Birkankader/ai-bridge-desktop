import { RailToggleButton } from '@/components/AppShell/RailToggleButton';
import { WindowControls } from '@/components/AppShell/WindowControls';
import { useAppShellOrNull } from '@/components/AppShell/AppShellContext';
import { useTranslation } from '@/i18n';
import type { SettingsCategory } from './catalog';

/**
 * The content column's own header: one quiet row as tall as the chat's shell
 * header, carrying the page's name. The rail next to it is the settings
 * navigation, so there is no logo, breadcrumb or close button here; Back to
 * chat lives at the top of the rail.
 *
 * Its text is drawn in the same column as the scope tabs and the boxes
 * (`workbench-settings-column`), so the title's left edge lines up with the
 * form at every width, including the content's centred maximum width.
 *
 * While the rail is away the toggle that brings it back sits at the inline
 * start, as it does on every other page, so the way back does not move.
 */
export function SettingsHeader({ category }: { category: SettingsCategory }) {
  const { t } = useTranslation('settings');
  const shell = useAppShellOrNull();
  const showToggle = shell !== null && (!shell.railVisible || shell.narrow);

  return (
    <header data-window-drag className="workbench-settings-header flex h-[44px] shrink-0 items-center border-b border-border-default bg-surface-sunken">
      <div className="workbench-settings-column flex min-w-0 flex-1 items-center gap-2">
        {showToggle && <RailToggleButton />}
        <h1 className="m-0 min-w-0 flex-1 truncate text-[1rem] font-semibold leading-tight">
          {t(category.label)}
        </h1>
      </div>
      <WindowControls />
    </header>
  );
}
