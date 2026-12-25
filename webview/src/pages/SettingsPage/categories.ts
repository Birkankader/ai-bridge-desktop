import { Route } from '@/router';

/**
 * The settings pages, in the order they are shown. Apart from the catalog of their settings, which
 * brings every row's component with it: the command palette lists the pages without loading them.
 */

export type CategoryId =
  | 'model' | 'permissions' | 'chat' | 'tools' | 'commands' | 'plugins' | 'memory' | 'usage'
  | 'appearance' | 'shortcuts' | 'voice' | 'integrations' | 'system' | 'about';

/** The heading a page sits under in the settings navigation: what the agent does, or the app. */
export type CategorySection = 'agent' | 'app';

export interface SettingsCategory {
  id: CategoryId;
  route: Route;
  /** Its name, `nav.<id>` in the settings namespace. */
  label: string;
  /** What earlier releases called it, in every language: somebody who knows that name types it. */
  formerNames?: string;
  /** The navigation's heading it is listed under, `navSection.<id>`. */
  section: CategorySection;
  /**
   * The page holds at least one row that saves per project, so it shows the
   * All projects / This project tabs. catalog.test.ts keeps this equal to
   * "some entry on the page is marked `scoped`".
   */
  scoped: boolean;
  /** Left out where it means nothing. */
  available?: () => boolean;
}

export const SETTINGS_CATEGORIES: SettingsCategory[] = [
  { id: 'model', route: Route.SETTINGS_MODEL, label: 'nav.model', section: 'agent', scoped: true },
  { id: 'permissions', route: Route.SETTINGS_PERMISSIONS, label: 'nav.permissions', section: 'agent', scoped: true },
  { id: 'chat', route: Route.SETTINGS_CHAT, label: 'nav.chat', section: 'agent', scoped: true },
  { id: 'tools', route: Route.SETTINGS_TOOLS, label: 'nav.tools', section: 'agent', scoped: true },
  { id: 'commands', route: Route.SETTINGS_COMMANDS, label: 'nav.commands', section: 'agent', scoped: false },
  { id: 'plugins', route: Route.SETTINGS_PLUGINS, label: 'nav.plugins', section: 'agent', scoped: false },
  { id: 'memory', route: Route.SETTINGS_MEMORY, label: 'nav.memory', section: 'agent', scoped: false },
  { id: 'usage', route: Route.SETTINGS_USAGE, label: 'nav.usage', section: 'agent', scoped: false },
  { id: 'appearance', route: Route.SETTINGS_APPEARANCE, label: 'nav.appearance', section: 'app', scoped: true },
  { id: 'shortcuts', route: Route.SETTINGS_SHORTCUTS, label: 'nav.shortcuts', section: 'app', scoped: false },
  { id: 'voice', route: Route.SETTINGS_VOICE, label: 'nav.voice', section: 'app', scoped: false },
  { id: 'integrations', route: Route.SETTINGS_INTEGRATIONS, label: 'nav.integrations', section: 'app', scoped: false,
    formerNames: 'Entegrasyonlar Integrations' },
  { id: 'system', route: Route.SETTINGS_SYSTEM, label: 'nav.system', section: 'app', scoped: true,
    formerNames: 'Cihazlar ve sistem Devices & system' },
  { id: 'about', route: Route.SETTINGS_ABOUT, label: 'nav.about', section: 'app', scoped: false,
    formerNames: 'Hakkında ve tanılama About & diagnostics' },
];

/** The category a settings URL shows; the landing route and any unknown one show the first. */
export function categoryForRoute(route: Route): SettingsCategory {
  const categories = availableCategories();
  return categories.find((category) => category.route === route) ?? categories[0];
}

export function availableCategories(): SettingsCategory[] {
  return SETTINGS_CATEGORIES.filter((category) => category.available?.() ?? true);
}

export function categoryById(id: CategoryId): SettingsCategory {
  return SETTINGS_CATEGORIES.find((category) => category.id === id)!;
}
