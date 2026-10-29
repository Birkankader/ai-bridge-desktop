import { useState } from 'react';
import { useSettings } from '@/contexts/SettingsContext';
import { SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { McpModal } from '@/components/McpModal';
import { NativeMcpPanel } from '@/components/NativeMcp';

/** Settings has no chat runtime; choose explicitly and mount only that runtime's panel. */
export function McpServersPanel() {
  const { settings } = useSettings();
  const { t } = useTranslation('settings');
  const [runtime, setRuntime] = useState(settings[SettingKey.HARNESS] === 'native' ? 'native' : 'claude');
  return <div>
    <label className="flex items-center gap-3 px-4 pt-4 text-sm">{t('nativeMcp.runtime')}
      <select className="rounded border border-border-default bg-surface-base px-3 py-2" value={runtime} onChange={event => setRuntime(event.target.value)}>
        <option value="native">AI Bridge</option><option value="claude">Claude Code</option>
      </select>
    </label>
    {runtime === 'native' ? <NativeMcpPanel embedded onClose={() => {}} /> : <McpModal embedded onClose={() => {}} />}
  </div>;
}
