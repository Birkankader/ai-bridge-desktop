import { ServerStackIcon } from '@heroicons/react/24/outline';
import { OPEN_MCP_MODAL_EVENT } from '@/commandPalette/sections/customize/items';
import { useTranslation } from '@/i18n';

/** Opens the MCP servers dialog, the one `/mcp` in the command palette opens. */
export function openMcpServers() {
  window.dispatchEvent(new CustomEvent(OPEN_MCP_MODAL_EVENT));
}

export function McpServersButton() {
  const { t } = useTranslation('commandPalette');
  const label = t('customize.mcpServers');

  return (
    <button
      type="button"
      onClick={openMcpServers}
      className="p-1 rounded transition-colors text-text-secondary hover:text-text-primary hover:bg-surface-hover"
      title={label}
      aria-label={label}
    >
      <ServerStackIcon className="w-5 h-5" />
    </button>
  );
}
