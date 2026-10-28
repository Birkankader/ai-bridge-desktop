import { StaticItem } from '../../types';
import { i18n } from '@/i18n';
import { enKeyword } from '../../enKeyword';
import { TOGGLE_RAIL_EVENT, toggleRailShortcutLabel } from '@/components/AppShell/railState';

/**
 * Shows or hides the session rail of the app shell. The key binding
 * (Ctrl/Cmd+B, registered in CommandPaletteProvider) sends the same event, and
 * the item shows it.
 */
export const createToggleSidebarItem = (): StaticItem =>
  new StaticItem('toggle-sidebar', i18n.t('commandPalette:context.toggleSidebar'), {
    keywords: [enKeyword('commandPalette:context.toggleSidebar'), 'sidebar', 'rail', 'sessions'],
    disabled: false,
    valueComponent: () => (
      <span className="text-[0.8461rem] text-text-secondary whitespace-nowrap">{toggleRailShortcutLabel()}</span>
    ),
    action: async () => {
      window.dispatchEvent(new CustomEvent(TOGGLE_RAIL_EVENT));
    },
  });
