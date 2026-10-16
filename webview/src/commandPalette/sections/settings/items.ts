import { i18n } from '@/i18n';
import { StaticItem } from '../../types';
import { enKeyword } from '../../enKeyword';
import { Route } from '@/router';
import { openSettingsAt } from '@/utils/openSettingsAt';

/**
 * Built on demand (not a module-eval constant) so the labels resolve against
 * the current locale after i18n init. Called once when the registry registers
 * the Settings section. Note: the "/login" alias label is a slash-command
 * token, not a translatable phrase, so it stays a literal.
 */
export const getSettingsItems = (): StaticItem[] => [
  new StaticItem('general-config', i18n.t('commandPalette:settings.generalConfig'), {
    disabled: false,
    keywords: [enKeyword('commandPalette:settings.generalConfig')],
    action: async () => {
      await openSettingsAt(Route.SETTINGS_GENERAL);
    },
  }),
];
