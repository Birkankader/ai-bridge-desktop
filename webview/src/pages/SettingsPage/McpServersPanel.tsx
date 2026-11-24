import { useState } from 'react';
import { useSettings } from '@/contexts/SettingsContext';
import { SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { HARNESS_LABELS } from '@/shared';
import { McpModal } from '@/components/McpModal';
import { NativeMcpPanel } from '@/components/NativeMcp';

/** The agents that have MCP servers of their own. */
const MCP_RUNTIMES = ['native', 'claude'] as const;

/**
 * Settings has no chat runtime; choose explicitly and mount only that runtime's panel.
 * The choice is the same segmented control as the agent switch of Agents & models.
 */
export function McpServersPanel() {
  const { settings } = useSettings();
  const { t } = useTranslation('settings');
  const [runtime, setRuntime] = useState<typeof MCP_RUNTIMES[number]>(settings[SettingKey.HARNESS] === 'native' ? 'native' : 'claude');
  return <div>
    <div className="px-4 pt-4">
      <div className="workbench-settings-scope-group flex-wrap" role="group" aria-label={t('nativeMcp.runtime')}>
        {MCP_RUNTIMES.map((id) => (
          <button key={id} type="button" aria-pressed={id === runtime} onClick={() => setRuntime(id)} className="transition-colors">
            {HARNESS_LABELS[id]}
          </button>
        ))}
      </div>
    </div>
    {runtime === 'native' ? <NativeMcpPanel embedded onClose={() => {}} /> : <McpModal embedded onClose={() => {}} />}
  </div>;
}
