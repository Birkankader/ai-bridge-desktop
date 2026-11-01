import { useState } from 'react';
import { useSettings } from '@/contexts/SettingsContext';
import { SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { Select } from '@/components/Select';
import { McpModal } from '@/components/McpModal';
import { NativeMcpPanel } from '@/components/NativeMcp';

/** Settings has no chat runtime; choose explicitly and mount only that runtime's panel. */
export function McpServersPanel() {
  const { settings } = useSettings();
  const { t } = useTranslation('settings');
  const [runtime, setRuntime] = useState(settings[SettingKey.HARNESS] === 'native' ? 'native' : 'claude');
  return <div>
    <div className="flex items-center gap-3 px-4 pt-4 text-sm">
      <span>{t('nativeMcp.runtime')}</span>
      <Select
        value={runtime}
        ariaLabel={t('nativeMcp.runtime')}
        options={[
          { value: 'native', label: 'AI Bridge' },
          { value: 'claude', label: 'Claude Code' },
        ]}
        onChange={setRuntime}
        className="rounded border border-border-default bg-surface-base px-3 py-2"
      />
    </div>
    {runtime === 'native' ? <NativeMcpPanel embedded onClose={() => {}} /> : <McpModal embedded onClose={() => {}} />}
  </div>;
}
