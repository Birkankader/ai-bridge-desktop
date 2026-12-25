import { useState } from 'react';
import { useSettings } from '@/contexts/SettingsContext';
import { SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { HARNESS_LABELS } from '@/shared';
import { McpModal } from '@/components/McpModal';
import { NativeMcpPanel } from '@/components/NativeMcp';
import { Tabs } from '@/components/Tabs';
import { SettingSection } from './common';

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
  return (
    <SettingSection
      title={t('common:mcpModal.title')}
      titleAction={
        <Tabs
          look="segmented"
          label={t('nativeMcp.runtime')}
          className="flex-wrap"
          value={runtime}
          onSelect={setRuntime}
          items={MCP_RUNTIMES.map((id) => ({ id, label: HARNESS_LABELS[id] }))}
        />
      }
    >
      {runtime === 'native' ? <NativeMcpPanel embedded onClose={() => {}} /> : <McpModal embedded onClose={() => {}} />}
    </SettingSection>
  );
}
