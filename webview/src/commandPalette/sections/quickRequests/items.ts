import { i18n } from '@/i18n';
import { StaticItem } from '../../types';
import { enKeyword } from '../../enKeyword';
import { insertIntoComposer } from '@/pages/ChatPage/ChatInput/composerEvents';

const REQUESTS = ['explain', 'refactor', 'test', 'fix'] as const;

/**
 * Ready-made requests, written into the composer for the user to edit and send
 * — nothing is sent from here. They used to be chips over the composer behind
 * the toolbar's options toggle.
 */
export const getQuickRequestItems = (): StaticItem[] => REQUESTS.map(id =>
  new StaticItem(`quick-${id}`, i18n.t(`commandPalette:quickRequests.${id}`), {
    disabled: false,
    keywords: [`/${id}`, enKeyword(`commandPalette:quickRequests.${id}`)],
    action: async () => {
      insertIntoComposer(i18n.t(`chat:suggestedCommands.${id}`));
    },
  }));
