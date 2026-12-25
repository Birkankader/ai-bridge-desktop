import { IconType } from '@/types/commandPalette';
import { i18n } from '@/i18n';
import { StaticItem } from '../../types';
import { enKeyword } from '../../enKeyword';

export const OPEN_MCP_MODAL_EVENT = 'open-mcp-modal';

/**
 * Built on demand (not a module-eval constant) so the labels resolve against
 * the current locale after i18n init. Called once when the registry registers
 * the Customize section.
 */
export const getCustomizeItems = (): StaticItem[] => [
  new StaticItem('manage-mcp', i18n.t('commandPalette:customize.mcpServers'), {
    disabled: false,
    // Label is "MCP servers" (matches "/mcp"); these keywords also surface it
    // for "/manage-mcp" and the bare "/manage" query.
    keywords: ['manage-mcp', 'mcp', enKeyword('commandPalette:customize.mcpServers')],
    action: async () => {
      window.dispatchEvent(new CustomEvent(OPEN_MCP_MODAL_EVENT));
    },
  }),
  new StaticItem('open-terminal', i18n.t('commandPalette:customize.openInTerminal'), {
    keywords: [enKeyword('commandPalette:customize.openInTerminal')],
    icon: IconType.Terminal,
    disabled: false,
    serviceAction: async (services) => {
      const workingDir = services.session.workingDirectory ?? '';
      await services.adapter.openTerminal(workingDir);
    },
  }),
];
